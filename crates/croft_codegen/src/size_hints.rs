//! Size hints: a `Length`, a `Range` or a target setting that would fit
//! what a program actually holds on one target, with the bytes it would
//! save there. A size hint never changes the program: `croft size` lists a
//! target's, and the editor shows each on its line.
//!
//! A size is known when a literal, a `Length` or a `Range` is behind it,
//! and not when it comes from the target's default (`strings_length`,
//! `bytes_length` or the items a list holds), as for typed input. To tell
//! them apart, the program is written a second time with each default
//! moved: a size that moves with them comes from one.
//!
//! A field gets a smaller size only when every place that gives it a value
//! has a known size, and a bigger one when a single place is known to give
//! it more than it holds, so it's cut short. A whole-number field gets a
//! `Range` only when every value it's given is known.

use std::collections::{HashMap, HashSet};

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::{Program, TargetConfig, Type};
use croft_syntax::ast::{ConstraintUse, ExprId, Field};
use croft_syntax::Span;

use crate::generator::Defaults;
use crate::names::source_place;
use crate::report::generate_with_defaults;
use crate::types::bounds::{is_bytes, is_string, list_item};
use crate::types::constant::evaluate;
use crate::types::memory::Layout;
use crate::types::width::width_for;
use crate::value_sizes::{key, Holds, ValueSizes};
use crate::Generator;

/// How far each default is moved to see which sizes come from it.
const MOVED_BY: i64 = 1000;

/// A suggestion for a `Length`, `Range` or target setting, and what it
/// would save on one target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SizeHint {
    /// The name it's for: a field's, a function's, or the target's in
    /// `croft.toml`.
    pub span: Span,
    /// Where that is, as `file:line`.
    pub place: String,
    /// The exact text to write there, such as `text: String where Length(0, 48)`.
    pub write: String,
    /// The bytes it saves on the target. For a field or a result, that's in
    /// each value; for a setting, it's the whole program.
    /// Less than nothing for a size hint that keeps a value whole.
    pub saves: i64,
    /// Short notes for a table, such as `lowers your Length`.
    pub notes: Vec<String>,
    sentence: Sentence,
}

/// What a size hint says, apart from the targets it's on.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Sentence {
    /// A field never holds more than `most`.
    FieldSmaller {
        subject: String,
        most: Holds,
        length: String,
        instead: Option<String>,
        owner: String,
        field: String,
        adapter: Option<String>,
        saved: bool,
    },
    /// A field can be given `given`, at `at`, more than the `room` its
    /// type holds.
    FieldBigger {
        subject: String,
        given: Holds,
        at: String,
        room: i64,
        kind: String,
        length: String,
    },
    /// A whole-number field is only ever `low` to `high`.
    Range {
        subject: String,
        low: i64,
        high: i64,
        bytes: i64,
        before: i64,
        instead: Option<String>,
    },
    /// A function never gives back more than `most`.
    ResultSmaller { subject: String, most: Holds },
    /// A function can give back `given`, more than the `room` its result holds.
    ResultBigger {
        subject: String,
        given: Holds,
        room: i64,
        kind: String,
    },
    /// No string, or `Bytes`, on the target needs more than `most`.
    Setting {
        setting: &'static str,
        most: i64,
        bytes: bool,
        per: i64,
        all: Option<i64>,
        target: String,
    },
}

impl SizeHint {
    /// Whether it's for a target's setting, whose saving overlaps those of
    /// the fields kept in that setting's size.
    pub fn is_setting(&self) -> bool {
        matches!(self.sentence, Sentence::Setting { .. })
    }

    /// What the size hint says, after `size hint: `. `on` names the
    /// targets it's for, such as `` `desktop` and `atari_st` ``, or is
    /// nothing when it's the same on every target.
    pub fn message(&self, on: Option<&str>) -> String {
        let on = on.map(|on| format!(" on {on}")).unwrap_or_default();
        let saves = count(self.saves.abs(), "byte");
        let write = &self.write;

        match &self.sentence {
            Sentence::FieldSmaller {
                subject,
                most,
                length,
                instead,
                owner,
                field,
                adapter,
                saved,
            } => {
                let instead = (instead.as_ref())
                    .map(|written| format!(" instead of `{written}`"))
                    .unwrap_or_default();

                let mut message = format!(
                    "`{subject}` never holds more than {}{on}; `{length}`{instead} would save \
                     {saves} per `{owner}`",
                    held(*most)
                );

                if let Some(adapter) = adapter {
                    message += &format!(
                        ". That's exactly what `{adapter}` has now, so adding a value there means raising it"
                    );
                }

                if *saved {
                    message += &format!(
                        ". `{owner}` is saved, so older saves with a longer `{field}` won't load"
                    );
                }

                message
            }
            Sentence::FieldBigger {
                subject,
                given,
                at,
                room,
                kind,
                length,
            } => format!(
                "`{subject}` can be given {} ({at}), more than the {room} a `{kind}` holds{on}, \
                 so it's cut short; `{length}` keeps it whole",
                held(*given)
            ),
            Sentence::Range {
                subject,
                low,
                high,
                bytes,
                before,
                instead,
            } => {
                let instead = (instead.as_ref())
                    .map(|written| format!(" instead of `{written}`"))
                    .unwrap_or_default();

                format!(
                    "`{subject}` is only ever {low} to {high}{on}; `Range({low}, {high})`{instead} \
                     would keep it in {} instead of {before}",
                    count(*bytes, "byte")
                )
            }
            Sentence::ResultSmaller { subject, most } => format!(
                "`{subject}` never gives back more than {}{on}; `{write}` would save {saves} \
                 in each copy",
                held(*most)
            ),
            Sentence::ResultBigger {
                subject,
                given,
                room,
                kind,
            } => format!(
                "`{subject}` can give back {}, more than the {room} a `{kind}` holds{on}, so \
                 it's cut short; `{write}` keeps it whole",
                held(*given)
            ),
            Sentence::Setting {
                setting,
                most,
                bytes,
                per,
                all,
                target,
            } => {
                let (what, unit, each) = match bytes {
                    true => ("`Bytes`", "value", "`Bytes`"),
                    false => ("string", "character", "string"),
                };

                let all = all.map(|all| format!(", {all} in all")).unwrap_or_default();

                format!(
                    "no {what} on `{target}` needs more than {}; `{setting} = {most}` would save \
                     {} per {each}{all}",
                    count(*most, unit),
                    count(*per, "byte")
                )
            }
        }
    }
}

/// `n` of `thing`, with an `s` unless there's one.
fn count(n: i64, thing: &str) -> String {
    match n {
        1 => format!("1 {thing}"),
        n => format!("{n} {thing}s"),
    }
}

/// What a value holds, in words: `48 characters` or `3 items`.
fn held(holds: Holds) -> String {
    match holds {
        Holds::Characters(n) => count(n, "character"),
        Holds::Values(n) => count(n, "value"),
        Holds::Items(n) => count(n, "item"),
    }
}

/// Where a name or value is written: its source, line and column.
type At = (u32, u32, u32);

/// The most characters, and `Bytes` values, any string and any `Bytes` in
/// a value holds.
type Inside = (Option<i64>, Option<i64>);

/// What each place gives one field: `None` when it isn't known there.
type Given = HashMap<At, Option<i64>>;

/// One place a field is given a value, as writing the program saw it.
#[derive(Debug, Clone)]
pub(crate) struct FieldSite {
    /// The value given, or the field's name when it's given a name of the
    /// same name.
    pub span: Span,
    /// How many characters, values or items it holds, when that's known
    /// here at all.
    pub held: Option<i64>,
    /// The whole numbers it can be, when that's known.
    pub range: Option<(i64, i64)>,
    /// The adapter whose operation gives it, if one does.
    pub adapter: Option<String>,
}

/// What writing the program saw while size hints watched.
#[derive(Debug, Default)]
pub(crate) struct Observed {
    /// The type each expression was worked out as.
    pub evaluated: HashMap<ExprId, Type>,
    /// Every value given to each field, by its owner and name.
    pub fields: HashMap<(Resolved, String), Vec<FieldSite>>,
    /// The widest each function's body gives back, before it's cut to its
    /// declared result.
    pub results: HashMap<Resolved, Type>,
    /// What each call to a port gives back: the most any string and any
    /// `Bytes` in it holds.
    pub inputs: HashMap<At, Inside>,
    /// Types a native function gives back values of, made where writing
    /// can't see.
    pub outside: HashSet<Resolved>,
}

/// What one writing of the program found, in numbers, so the writing with
/// its defaults moved can be set beside it.
struct Watched {
    sizes: ValueSizes,
    /// What each place gives each field: `None` when it isn't known there.
    fields: HashMap<(Resolved, String), Given>,
    /// What each function's body gives back.
    results: HashMap<Resolved, Option<i64>>,
    inputs: HashMap<At, Inside>,
}

/// Every size hint for `program` on `target`, most saved first, after
/// those that keep a value whole.
pub fn size_hints(program: &Program, target: &str) -> Result<Vec<SizeHint>, String> {
    Ok(sizes_and_hints(program, target)?.1)
}

/// The size of every value on `target`, as `value_sizes` gives them, and
/// every size hint, from one writing of the program and one with its
/// defaults moved.
pub fn sizes_and_hints(
    program: &Program,
    target: &str,
) -> Result<(ValueSizes, Vec<SizeHint>), String> {
    let generator = Generator::new(program, target)?;
    let moved = moved_defaults(program, target);

    let (watched, moved) = std::thread::scope(|scope| {
        let thread = scope.spawn(move || {
            let generator = Generator::with_defaults(program, target, moved)?;
            Ok::<Watched, String>(generator.watch())
        });

        let watched = generator.watch();

        (watched, thread.join())
    });

    let moved = moved.map_err(|_| "working out size hints stopped".to_string())??;
    let hints = generator.hints(&watched, &moved);

    Ok((watched.sizes, hints))
}

/// The target's defaults, each moved by `MOVED_BY`.
fn moved_defaults(program: &Program, target: &str) -> Defaults {
    let config = (program.manifest.as_ref()).and_then(|manifest| manifest.target(target));

    let moved = |config: &TargetConfig, length: u32| {
        let length = i64::from(length);
        let moved = match length + MOVED_BY > i64::from(config.max_length()) {
            true => length - MOVED_BY,
            false => length + MOVED_BY,
        };

        moved as u32
    };

    Defaults {
        strings_length: config.map(|config| moved(config, config.strings_length)),
        bytes_length: config.map(|config| moved(config, config.bytes_length)),
        list: Some(crate::types::sizes::DEFAULT_LIST_CAPACITY + MOVED_BY),
    }
}

impl<'a> Generator<'a> {
    /// Whether writing is watched for size hints: not while sizes settle.
    pub(crate) fn watching(&self) -> bool {
        self.observing.get() && !self.settling.get()
    }

    /// Notes `site`, a value given to field `field` of `owner`.
    pub(crate) fn observe_site(&self, owner: &Resolved, field: &str, site: FieldSite) {
        let mut observed = self.observed.borrow_mut();

        (observed.fields.entry((owner.clone(), field.to_string())))
            .or_default()
            .push(site);
    }

    /// Notes `returned`, what the body of `function` gives back.
    pub(crate) fn observe_result(&self, function: &Resolved, returned: &Type) {
        let mut observed = self.observed.borrow_mut();

        let widest = match observed.results.get(function) {
            Some(earlier) => self.wider(earlier, returned),
            None => returned.clone(),
        };

        observed.results.insert(function.clone(), widest);
    }

    /// Notes every value, entity, aggregate and enum a value of `ty`
    /// holds, itself included, in `outside`.
    pub(crate) fn made_outside(&self, ty: &Type, outside: &mut HashSet<Resolved>) {
        for named in self.types_in(ty) {
            outside.insert(named);
        }
    }

    /// Every value, entity, aggregate and enum a value of `ty` holds,
    /// itself included.
    fn types_in(&self, ty: &Type) -> HashSet<Resolved> {
        let mut found = HashSet::new();
        let mut waiting = vec![ty.clone()];

        while let Some(ty) = waiting.pop() {
            match ty {
                Type::Named(named) if found.insert(named.clone()) => match named.kind {
                    SymbolKind::Enum => {
                        let fields = self.variants(&named).into_iter().flat_map(|v| v.fields);
                        waiting.extend(fields.map(|(_, ty)| ty));
                    }
                    SymbolKind::Value
                    | SymbolKind::Entity
                    | SymbolKind::Aggregate
                    | SymbolKind::Event => {
                        let fields = self.struct_fields(&named).into_iter();
                        waiting.extend(fields.map(|(_, ty, _)| ty));
                    }
                    _ => {}
                },
                Type::List(item)
                | Type::SizedList(item, _)
                | Type::Set(item)
                | Type::Option(item) => waiting.push(*item),
                Type::Map(a, b) | Type::Result(a, b) => waiting.extend([*a, *b]),
                _ => {}
            }
        }

        found
    }

    /// How many characters, values or items a value of `ty` holds, or
    /// nothing for a type that isn't a string, `Bytes` or collection.
    pub(crate) fn held_amount(&self, ty: &Type) -> Option<i64> {
        match self.holds(ty)? {
            Holds::Characters(n) | Holds::Values(n) | Holds::Items(n) => Some(n),
        }
    }

    /// Writes the program as `value_sizes` does, watching what each field
    /// and result is given.
    fn watch(&self) -> Watched {
        self.observing.set(true);
        let sizes = self.final_sizes();
        self.observing.set(false);

        let observed = self.observed.borrow();

        let fields = (observed.fields.iter())
            .map(|(field, sites)| (field.clone(), merged(sites)))
            .collect();

        let results = (observed.results.iter())
            .map(|(function, ty)| (function.clone(), self.held_amount(ty)))
            .collect();

        Watched {
            sizes,
            fields,
            results,
            inputs: observed.inputs.clone(),
        }
    }

    /// Every size hint, from `watched`, this writing, and `moved`, the one
    /// with the defaults moved.
    fn hints(&self, watched: &Watched, moved: &Watched) -> Vec<SizeHint> {
        use SymbolKind::{Aggregate, Entity, Event, Value};

        let saved = self.saved_types();
        let mut hints = Vec::new();

        // What each field with the target's default size never holds more
        // than, by its name, when that's known: a setting can't go lower.
        let mut defaults: Given = HashMap::new();

        for kind in [Value, Entity, Aggregate, Event] {
            for named in self.model.all(kind) {
                let skipped = named.context.starts_with("Std.")
                    || self.model.is_error(&Type::Named(named.clone()))
                    || self.is_single_value(&named);

                if skipped {
                    continue;
                }

                for (name, ty, field) in self.model.fields(&named) {
                    let current = self.own_size(&named, &name).unwrap_or_else(|| ty.clone());
                    let this = FieldHint {
                        owner: &named,
                        variant: None,
                        name: &name,
                        ty: &ty,
                        current,
                        field,
                        saved: saved.contains(&named),
                    };

                    hints.extend(self.field_hints(&this, watched, moved, &mut defaults));
                }
            }
        }

        for named in self.model.all(SymbolKind::Enum) {
            hints.extend(self.variant_hints(&named, watched, moved, &saved, &mut defaults));
        }

        hints.extend(self.result_hints(watched, moved));

        for bytes in [false, true] {
            hints.extend(self.setting_hint(bytes, watched, moved, &defaults));
        }

        hints.sort_by(|a, b| {
            (a.saves >= 0)
                .cmp(&(b.saves >= 0))
                .then(b.saves.cmp(&a.saves))
                .then(a.place.cmp(&b.place))
        });

        hints
    }

    /// The size hints for the fields of each variant of the enum `named`.
    fn variant_hints(
        &self,
        named: &Resolved,
        watched: &Watched,
        moved: &Watched,
        saved: &HashSet<Resolved>,
        defaults: &mut Given,
    ) -> Vec<SizeHint> {
        if named.context.starts_with("Std.") || self.model.is_error(&Type::Named(named.clone())) {
            return Vec::new();
        }

        let Some(decl) = (self.program.contexts.get(&named.context))
            .and_then(|context| context.enums.iter().find(|e| e.name.name == named.name))
        else {
            return Vec::new();
        };

        let mut hints = Vec::new();

        for variant in self.variants(named) {
            let Some(written) = decl.variants.iter().find(|v| v.name.name == variant.name) else {
                continue;
            };

            for (name, ty) in &variant.fields {
                let Some(field) = written.fields.iter().find(|f| f.name.name == *name) else {
                    continue;
                };

                let checked = crate::types::bounds::unbounded(ty);

                let this = FieldHint {
                    owner: named,
                    variant: Some(&variant.name),
                    name,
                    ty: &checked,
                    current: ty.clone(),
                    field,
                    saved: saved.contains(named),
                };

                hints.extend(self.field_hints(&this, watched, moved, defaults));
            }
        }

        hints
    }

    /// The size hints for one field: a smaller or bigger `Length`, or a
    /// `Range`. Notes in `defaults` what a field kept in the target's
    /// default size never holds more than.
    fn field_hints(
        &self,
        this: &FieldHint,
        watched: &Watched,
        moved: &Watched,
        defaults: &mut Given,
    ) -> Vec<SizeHint> {
        let field_key = (this.owner.clone(), this.name.to_string());
        let sites = watched.fields.get(&field_key);
        let moved_sites = moved.fields.get(&field_key);

        // A site's size is known when the moved defaults didn't move it.
        let known = |at: &At, held: Option<i64>| {
            held.is_some() && moved_sites.and_then(|sites| sites.get(at)) == Some(&held)
        };

        // A value a native function gives back is made out of sight.
        let outside = self.observed.borrow().outside.contains(this.owner);

        let all_known = !outside
            && sites.is_some_and(|sites| {
                !sites.is_empty() && sites.iter().all(|(at, held)| known(at, *held))
            });

        let most = (sites.into_iter().flatten())
            .filter_map(|(_, held)| *held)
            .max()
            .unwrap_or(0);

        if matches!(this.current, Type::String | Type::Bytes) {
            let held = all_known.then_some(most);
            defaults.insert(key(this.field.name.span), held);
        }

        if *this.ty == Type::Int {
            return self.range_hint(this).into_iter().collect();
        }

        let Some(room) = self.field_room(&this.current) else {
            return Vec::new();
        };

        let length = self.length_bound(&this.owner.context, &this.field.constraints);

        if all_known && most < room {
            return self
                .smaller_field(this, most, length.is_some())
                .into_iter()
                .collect();
        }

        // The longest value known to be given, and where it is.
        let longest = (sites.into_iter().flatten())
            .filter(|(at, held)| known(at, **held))
            .map(|(at, held)| (held.unwrap_or(0), *at))
            .max();

        match longest {
            Some((given, at)) if length.is_none() && given > room => self
                .bigger_field(this, given, at, room)
                .into_iter()
                .collect(),
            _ => Vec::new(),
        }
    }

    /// How many characters, values or items a field kept as `current`
    /// holds, for a string, `Bytes` or list: the fields a `Length` sizes.
    fn field_room(&self, current: &Type) -> Option<i64> {
        let sized = is_string(current) || is_bytes(current) || list_item(current).is_some();

        sized.then(|| self.held_amount(current)).flatten()
    }

    /// `current`, a string, `Bytes` or list, holding `most` instead.
    fn holding(&self, current: &Type, most: i64) -> Type {
        let most = most.clamp(1, self.max_length()) as u32;

        match current {
            ty if is_string(ty) => Type::Text(most),
            ty if is_bytes(ty) => Type::SizedBytes(most),
            ty => Type::SizedList(
                Box::new(list_item(ty).cloned().unwrap_or(Type::Unknown)),
                most,
            ),
        }
    }

    /// What `most` held by a value of `current` is, in words' terms.
    fn as_held(&self, current: &Type, most: i64) -> Holds {
        match current {
            ty if is_string(ty) => Holds::Characters(most),
            ty if is_bytes(ty) => Holds::Values(most),
            _ => Holds::Items(most),
        }
    }

    /// The hint that a field never holds more than `most`, when that saves
    /// bytes.
    fn smaller_field(&self, this: &FieldHint, most: i64, has_length: bool) -> Option<SizeHint> {
        let hinted = self.memory_layout(&self.holding(&this.current, most));
        let saves = self.owner_saves(this, hinted);

        if saves <= 0 {
            return None;
        }

        let low = self.length_low(&this.owner.context, &this.field.constraints, most);
        let length = format!("Length({low}, {most})");
        let written_length = this.written("Length");

        let sites = self.sites_of(this);
        let in_adapters = !sites.is_empty() && sites.iter().all(|site| site.adapter.is_some());
        let adapter = (in_adapters)
            .then(|| sites.iter().find_map(|site| site.adapter.clone()))
            .flatten();

        let mut notes = Vec::new();

        if has_length {
            notes.push("lowers your Length".to_string());
        }

        if adapter.is_some() {
            notes.push("no room to add more".to_string());
        }

        if this.saved {
            notes.push("changes the save format".to_string());
        }

        Some(SizeHint {
            span: this.field.name.span,
            place: self.place(this.field.name.span),
            write: field_text(this.field, "Length", &length),
            saves,
            notes,
            sentence: Sentence::FieldSmaller {
                subject: this.subject(),
                most: self.as_held(&this.current, most),
                length,
                instead: written_length,
                owner: owner_name(this.owner),
                field: this.name.to_string(),
                adapter,
                saved: this.saved,
            },
        })
    }

    /// The hint that a field can be given `given`, at `at`, more than the
    /// `room` it holds, so it's cut short.
    fn bigger_field(&self, this: &FieldHint, given: i64, at: At, room: i64) -> Option<SizeHint> {
        let hinted = self.memory_layout(&self.holding(&this.current, given));
        let saves = self.owner_saves(this, hinted);
        let length = format!("Length(0, {given})");

        let at = Span {
            source: croft_syntax::SourceId(at.0),
            line: at.1,
            column: at.2,
        };

        Some(SizeHint {
            span: this.field.name.span,
            place: self.place(this.field.name.span),
            write: field_text(this.field, "Length", &length),
            saves,
            notes: vec!["cut short now".to_string()],
            sentence: Sentence::FieldBigger {
                subject: this.subject(),
                given: self.as_held(&this.current, given),
                at: self.place(at),
                room,
                kind: kind_name(&this.current),
                length,
            },
        })
    }

    /// The hint that a whole-number field is only ever as much as every
    /// value given to it, when a `Range` would keep it in fewer bytes.
    fn range_hint(&self, this: &FieldHint) -> Option<SizeHint> {
        let sites = self.sites_of(this);

        if sites.is_empty() {
            return None;
        }

        let mut low = i64::MAX;
        let mut high = i64::MIN;

        for site in &sites {
            let (from, to) = site.range?;
            low = low.min(from);
            high = high.max(to);
        }

        let before = match this.variant {
            Some(_) => self.memory_size(&Type::Int),
            None => (self.struct_fields(this.owner).into_iter())
                .find(|(name, _, _)| name == this.name)
                .and_then(|(_, _, c)| self.c_layout(&c))
                .map_or(4, |layout| layout.size),
        };

        let hinted = self.c_layout(width_for(low, high))?;
        let saves = self.owner_saves(this, hinted);

        if hinted.size >= before || saves <= 0 {
            return None;
        }

        let range = format!("Range({low}, {high})");
        let written = this.written("Range");

        let mut notes = Vec::new();

        if written.is_some() {
            notes.push("lowers your Range".to_string());
        }

        Some(SizeHint {
            span: this.field.name.span,
            place: self.place(this.field.name.span),
            write: field_text(this.field, "Range", &range),
            saves,
            notes,
            sentence: Sentence::Range {
                subject: this.subject(),
                low,
                high,
                bytes: hinted.size,
                before,
                instead: written,
            },
        })
    }

    /// Every place writing the program saw a value given to the field.
    fn sites_of(&self, this: &FieldHint) -> Vec<FieldSite> {
        let observed = self.observed.borrow();
        let field_key = (this.owner.clone(), this.name.to_string());

        observed.fields.get(&field_key).cloned().unwrap_or_default()
    }

    /// The bytes one value of the field's owner saves with the field laid
    /// out as `hinted`.
    fn owner_saves(&self, this: &FieldHint, hinted: Layout) -> i64 {
        let now = self.memory_size(&Type::Named(this.owner.clone()));

        now - self.resized(this.owner, this.variant, this.name, hinted)
    }

    /// The least a `Length` among `constraints` allows, written in
    /// `context`, kept no more than `most`, or 0 when there's none.
    fn length_low(&self, context: &str, constraints: &[ConstraintUse], most: i64) -> i64 {
        let length = constraints
            .iter()
            .find(|c| !c.each && c.name.text() == "Length");

        let low = length
            .filter(|length| length.arguments.len() > 1)
            .and_then(|length| evaluate(self.program, &self.model, context, &length.arguments[0]));

        low.unwrap_or(0).clamp(0, most)
    }

    /// The size hints for exported functions' results: a function every
    /// call is in sight of already keeps its inferred size.
    fn result_hints(&self, watched: &Watched, moved: &Watched) -> Vec<SizeHint> {
        let mut hints = Vec::new();

        for (context_name, context) in &self.program.contexts {
            if context_name.starts_with("Std.") {
                continue;
            }

            for function in &context.functions {
                let Some(return_type) = &function.return_type else {
                    continue;
                };

                if !function.type_parameters.is_empty() {
                    continue;
                }

                let Some(found) = self.model.lookup(context_name, &function.name.name) else {
                    continue;
                };

                let is_function =
                    matches!(found.kind, SymbolKind::Function | SymbolKind::Operation);

                if !is_function || self.infers_sizes(&found) {
                    continue;
                }

                // What the result is kept in: its `Length`, or what its body
                // gives back, cut to its declared type.
                let declared = (self.result_of(&found))
                    .unwrap_or_else(|| self.function_result(context_name, function));

                let Some(room) = self.field_room(&declared) else {
                    continue;
                };

                let given = watched.results.get(&found).copied().flatten();
                let known = given.is_some() && moved.results.get(&found) == Some(&given);

                let Some(given) = given.filter(|_| known) else {
                    continue;
                };

                let has_length =
                    (self.length_bound(context_name, &function.return_constraints)).is_some();

                let bigger = given > room;

                if !bigger && given >= room || bigger && has_length {
                    continue;
                }

                let hinted = self.holding(&declared, given);
                let saves = self.memory_size(&declared) - self.memory_size(&hinted);

                if !bigger && saves <= 0 {
                    continue;
                }

                let low = match bigger {
                    true => 0,
                    false => self.length_low(context_name, &function.return_constraints, given),
                };

                let constraints = with_constraint(
                    &function.return_constraints,
                    "Length",
                    &format!("Length({low}, {given})"),
                );

                let subject = format!("{context_name}.{}", function.name.name);
                let most = self.as_held(&declared, given);

                let sentence = match bigger {
                    true => Sentence::ResultBigger {
                        subject,
                        given: most,
                        room,
                        kind: kind_name(&declared),
                    },
                    false => Sentence::ResultSmaller { subject, most },
                };

                let mut notes = Vec::new();

                if bigger {
                    notes.push("cut short now".to_string());
                }

                if has_length {
                    notes.push("lowers your Length".to_string());
                }

                hints.push(SizeHint {
                    span: function.name.span,
                    place: self.place(function.name.span),
                    write: format!(": {} where {constraints}", return_type.text()),
                    saves,
                    notes,
                    sentence,
                });
            }
        }

        hints
    }

    /// The size hint for `strings_length`, or with `bytes` for
    /// `bytes_length`: when every value kept in the target's default size
    /// is known, and none needs as much.
    fn setting_hint(
        &self,
        bytes: bool,
        watched: &Watched,
        moved: &Watched,
        defaults: &Given,
    ) -> Option<SizeHint> {
        let pick = |inside: (Option<i64>, Option<i64>)| match bytes {
            true => inside.1,
            false => inside.0,
        };

        // Anything a port gives back in the default size could be longer.
        for (at, inside) in &watched.inputs {
            if moved.inputs.get(at).map(|moved| pick(*moved)) != Some(pick(*inside)) {
                return None;
            }
        }

        let operations: HashSet<At> = (self.program.contexts.values())
            .flat_map(|context| context.ports.iter())
            .flat_map(|port| port.operations.iter())
            .map(|operation| key(operation.name.span))
            .collect();

        let mut most = None;

        for (at, size) in watched.sizes.all() {
            if size.borrowed || operations.contains(at) {
                continue;
            }

            let span = Span {
                source: croft_syntax::SourceId(at.0),
                line: at.1,
                column: at.2,
            };

            let moved_inside = moved.sizes.get(span).map(|moved| pick(moved.inside));

            if moved_inside == Some(pick(size.inside)) {
                continue;
            }

            // Kept in the default size: only a field every value of which
            // is known can say how much it needs.
            let needs = size
                .owner
                .as_ref()
                .and(defaults.get(at).copied().flatten())?;
            most = Some(most.unwrap_or(0).max(needs));
        }

        let most = most?.max(1);

        let setting = match bytes {
            true => "bytes_length",
            false => "strings_length",
        };

        let current = match bytes {
            true => self.sizes.bytes_capacity,
            false => self.sizes.string_capacity,
        };

        if most >= current {
            return None;
        }

        let config = (self.program.manifest.as_ref())?.target(&self.target)?;

        let defaults = match bytes {
            true => Defaults {
                bytes_length: Some(most as u32),
                ..Defaults::default()
            },
            false => Defaults {
                strings_length: Some(most as u32),
                ..Defaults::default()
            },
        };

        let (_, now) =
            generate_with_defaults(self.program, &self.target, Defaults::default()).ok()?;
        let (_, then) = generate_with_defaults(self.program, &self.target, defaults).ok()?;

        // The bytes each one with no `Length` takes, now and then.
        let each = |report: &crate::SizeReport| match bytes {
            true => report.bytes.as_ref().map(|bytes| bytes.default_bytes),
            false => Some(report.strings.default_bytes),
        };

        let per = each(&now)? - each(&then)?;

        if per <= 0 {
            return None;
        }

        // The static data and stack it saves, when the stack has a limit.
        let all = now
            .data_bytes()
            .zip(then.data_bytes())
            .map(|(now, then)| now - then);

        Some(SizeHint {
            span: config.name.span,
            place: self.place(config.name.span),
            write: format!("{setting} = {most}"),
            saves: all.unwrap_or(per),
            notes: Vec::new(),
            sentence: Sentence::Setting {
                setting,
                most,
                bytes,
                per,
                all,
                target: self.target.clone(),
            },
        })
    }

    /// Whether `named` is a type of its own around one value, such as
    /// `value Score: Int where Range(0, 999)`, whose size is its type's.
    fn is_single_value(&self, named: &Resolved) -> bool {
        (self.program.contexts.get(&named.context))
            .and_then(|context| context.values.iter().find(|v| v.name.name == named.name))
            .is_some_and(|decl| decl.single)
    }

    /// Every type a saved aggregate holds, itself included: what's saved.
    fn saved_types(&self) -> HashSet<Resolved> {
        (self.storages.keys())
            .filter_map(|repository| self.model.repository_aggregate(repository))
            .flat_map(|aggregate| self.types_in(&Type::Named(aggregate)))
            .collect()
    }

    /// Where `span` is, as `file:line`.
    fn place(&self, span: Span) -> String {
        let place = source_place(self.program, span);

        match place.rsplit_once(':') {
            Some((place, _)) => place.to_string(),
            None => place,
        }
    }
}

/// One field a size hint may be for.
struct FieldHint<'f> {
    /// The value, entity, aggregate, event or enum it's a field of.
    owner: &'f Resolved,
    /// The variant it's in, for an enum.
    variant: Option<&'f str>,
    name: &'f str,
    /// The type the checker gave it.
    ty: &'f Type,
    /// The type it's kept in.
    current: Type,
    field: &'f Field,
    /// Whether its owner is saved.
    saved: bool,
}

impl FieldHint<'_> {
    /// The field as messages name it: `Note.text`, or `Stop.Quay.name` in
    /// a variant.
    fn subject(&self) -> String {
        match self.variant {
            Some(variant) => format!("{}.{variant}.{}", owner_name(self.owner), self.name),
            None => format!("{}.{}", owner_name(self.owner), self.name),
        }
    }

    /// The field's own constraint called `name`, as written, if it has one.
    fn written(&self, name: &str) -> Option<String> {
        (self.field.constraints.iter())
            .find(|c| !c.each && c.name.text() == name)
            .map(constraint_text)
    }
}

/// A type's name as messages give it: an event's is `Bed.Admitted`.
fn owner_name(owner: &Resolved) -> String {
    owner.name.clone()
}

/// What a value of `ty` is called in a message: `String`, `Bytes` or
/// `List<Phrase>`.
fn kind_name(ty: &Type) -> String {
    match ty {
        ty if is_string(ty) => "String".to_string(),
        ty if is_bytes(ty) => "Bytes".to_string(),
        ty => match list_item(ty) {
            Some(item) => format!("List<{}>", crate::types::bounds::unbounded(item)),
            None => ty.to_string(),
        },
    }
}

/// A field as written, with `constraint` in place of its own constraint
/// called `name`, or first when it has none: `text: String where Length(0, 48)`.
fn field_text(field: &Field, name: &str, constraint: &str) -> String {
    format!(
        "{}: {} where {}",
        field.name.name,
        field.ty.text(),
        with_constraint(&field.constraints, name, constraint)
    )
}

/// `constraints` as written, with `constraint` in place of the one called
/// `name`, or first when there's none.
fn with_constraint(constraints: &[ConstraintUse], name: &str, constraint: &str) -> String {
    let mut parts = Vec::new();
    let mut placed = false;

    for written in constraints {
        if !placed && !written.each && written.name.text() == name {
            parts.push(constraint.to_string());
            placed = true;
            continue;
        }

        parts.push(constraint_text(written));
    }

    if !placed {
        parts.insert(0, constraint.to_string());
    }

    parts.join(", ")
}

/// A constraint as written, with its error after `or`.
fn constraint_text(constraint: &ConstraintUse) -> String {
    match &constraint.error {
        Some(error) => format!("{} or {}", constraint.text(), error.text()),
        None => constraint.text(),
    }
}

/// What every place in `sites` gives, by where it is: the most, or `None`
/// when any value given there isn't known.
fn merged(sites: &[FieldSite]) -> Given {
    let mut merged: Given = HashMap::new();

    for site in sites {
        let at = key(site.span);

        let most = match merged.get(&at) {
            Some(earlier) => earlier.zip(site.held).map(|(a, b)| a.max(b)),
            None => site.held,
        };

        merged.insert(at, most);
    }

    merged
}
