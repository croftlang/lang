//! Constants and constraints that go round in a circle. A constant's value
//! and a constraint's body may use other constants and constraints, but
//! never, through them, themselves: a constant like that has no value, and
//! checking a constraint like that never ends. Calls to functions aren't
//! followed here: a circle through one is reported with the other calls
//! that go round (`recursion`).

use std::collections::{HashMap, HashSet};

use croft_syntax::ast::{Expr, ExprKind, Statement};

use super::body::children;
use super::Checker;
use crate::facts::Meaning;
use crate::symbols::SymbolKind;

/// A constant or constraint: the context declaring it, and its name.
type Declaration = (String, String);

impl<'a> Checker<'a> {
    /// Reports each circle of constants and constraints once, at the first
    /// one declared, naming every step. One that only uses a circle isn't in
    /// it, so it isn't reported. Reads what bodies refer to, so it runs once
    /// they're checked.
    pub(super) fn check_cycles(&mut self) {
        let mut declared = Vec::new();
        let mut uses: HashMap<Declaration, Vec<Declaration>> = HashMap::new();

        for context in self.program.contexts.values() {
            let constants = (context.consts.iter()).map(|c| (&c.name, SymbolKind::Const, &c.value));

            let constraints =
                (context.constraints.iter()).map(|c| (&c.name, SymbolKind::Constraint, &c.body));

            for (name, kind, value) in constants.chain(constraints) {
                let declaration = (context.name.name.clone(), name.name.clone());

                uses.insert(declaration.clone(), self.declarations_used(value));
                declared.push((declaration, kind, name.span));
            }
        }

        let mut reported = HashSet::new();

        for (declaration, kind, span) in declared {
            if reported.contains(&declaration) {
                continue;
            }

            let Some(circle) = circle_from(&declaration, &uses) else {
                continue;
            };

            reported.extend(circle.iter().cloned());
            self.error(circle_message(&circle, kind), span);
        }
    }

    /// The constants and constraints `value` uses anywhere inside it, in
    /// the order they're written, once each.
    fn declarations_used(&self, value: &Expr) -> Vec<Declaration> {
        let mut used = Vec::new();
        let mut waiting = vec![value];

        while let Some(value) = waiting.pop() {
            let found = match self.facts.meanings.get(&value.id) {
                Some(Meaning::Const(found)) => Some(found),
                Some(Meaning::Declared(found)) if found.kind == SymbolKind::Constraint => {
                    Some(found)
                }
                _ => None,
            };

            if let Some(found) = found {
                let declaration = (found.context.clone(), found.name.clone());

                if !used.contains(&declaration) {
                    used.push(declaration);
                }
            }

            let mut inside = children(value);

            if let ExprKind::Block(statements) = &value.kind {
                inside.extend(statements.iter().map(statement_value));
            }

            // Last first, so the first written is the first taken.
            waiting.extend(inside.into_iter().rev());
        }

        used
    }
}

/// The expression a statement works out.
fn statement_value(statement: &Statement) -> &Expr {
    match statement {
        Statement::Let { value, .. } | Statement::Set(_, value) | Statement::Expr(value) => value,
    }
}

/// The way from `start` back to itself through what each declaration uses,
/// starting with `start`, or `None` when there's none.
fn circle_from(
    start: &Declaration,
    uses: &HashMap<Declaration, Vec<Declaration>>,
) -> Option<Vec<Declaration>> {
    /// Follows what `at` uses, with `way` the steps taken from `start` so
    /// far, and gives back the way once one leads back to `start`.
    fn follow(
        at: &Declaration,
        start: &Declaration,
        uses: &HashMap<Declaration, Vec<Declaration>>,
        way: &mut Vec<Declaration>,
        seen: &mut HashSet<Declaration>,
    ) -> bool {
        way.push(at.clone());

        for next in uses.get(at).into_iter().flatten() {
            if next == start {
                return true;
            }

            if seen.insert(next.clone()) && follow(next, start, uses, way, seen) {
                return true;
            }
        }

        way.pop();

        false
    }

    let mut way = Vec::new();
    let mut seen = HashSet::from([start.clone()]);

    follow(start, start, uses, &mut way, &mut seen).then_some(way)
}

/// What to tell the user about `circle`, which starts with a declaration of
/// `kind`. Names from another context than the first are written in full.
fn circle_message(circle: &[Declaration], kind: SymbolKind) -> String {
    let (context, first) = &circle[0];

    let named = |(owner, name): &Declaration| {
        if owner == context {
            return format!("`{name}`");
        }

        format!("`{owner}.{name}`")
    };

    let (word, outcome) = match kind {
        SymbolKind::Constraint => ("constraint function", "checking it never ends"),
        _ => ("constant", "it has no value"),
    };

    if circle.len() == 1 {
        return format!("{word} `{first}` uses itself, so {outcome}; write it without `{first}`");
    }

    let steps: Vec<String> = circle.iter().chain(&circle[..1]).map(named).collect();

    format!(
        "{word} `{first}` goes round in a circle: {} uses {}, so {outcome}; \
         write one of them without the one it uses",
        steps[0],
        steps[1..].join(", which uses "),
    )
}
