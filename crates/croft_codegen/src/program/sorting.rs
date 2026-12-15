//! Putting a list in order, written as functions on demand: stable merge
//! sorts. Whole numbers are sorted as they are, in a list of their own;
//! other items have their places sorted, so each is copied only once.

use croft_analysis::Type;

use crate::types::bounds::is_string;
use crate::Generator;

/// How many items each run starts with: runs this short are put in order
/// one item at a time before merging starts, which saves the three
/// shortest merge passes.
const FIRST_RUN: u16 = 8;

impl<'a> Generator<'a> {
    /// Whether a list of `item` is sorted as it is, rather than by places.
    /// Only whole numbers and decimals are: each is a `croft_int`, four
    /// bytes, as long as the two places a sort by places keeps for it, so
    /// the room the sort takes in the frame doesn't grow. A string or a
    /// `Float` (a `double`, eight bytes on most machines) would make it grow.
    pub fn sorts_in_place(&self, item: &Type) -> bool {
        matches!(item, Type::Int | Type::Decimal(_))
    }

    /// The name of the function that puts `length` whole numbers in order
    /// where they are, generated later.
    ///
    /// It is called as `name(items, length, room)`: `room` is as long as
    /// `items` and only used while it works.
    pub fn sort_in_place_for(&self, item: &Type) -> String {
        let c_type = self.c_type(item);
        let name = format!("croft_sort_{}", c_type.trim_start_matches("croft_"));
        let signature =
            format!("void {name}({c_type} *items, croft_length length, {c_type} *room)");

        self.add_sort(&name, signature, || sort_values_body(&c_type));

        name
    }

    /// The name of the function that puts the places of `length` items of
    /// `item`, a number or a string, in order, generated later. Every list
    /// whose items have the same C type shares one.
    ///
    /// It is called as `name(items, length, order, room)`: `order` comes
    /// back holding each item's place, first to last, and `room` is as long
    /// and only used while it works. `items` is only read, but is not a
    /// `const` pointer: gcc warns that the items of an empty list passed as
    /// one may be read before they are set.
    pub fn sort_order_for(&self, item: &Type) -> String {
        let c_type = self.c_type(item);
        let name = format!("croft_order_{}", c_type.trim_start_matches("croft_"));
        let signature = format!(
            "void {name}({c_type} *items, croft_length length, croft_length *order, croft_length *room)"
        );

        let comes_first = if is_string(item) {
            "croft_string_compare(CROFT_VIEW(items[from[right]]), CROFT_VIEW(items[from[left]])) < 0"
        } else {
            "items[from[right]] < items[from[left]]"
        };

        self.add_sort(&name, signature, || sort_order_body(comes_first));

        name
    }

    /// Asks for the sort function `name` once, keeping its signature and
    /// the body `body` writes.
    fn add_sort(&self, name: &str, signature: String, body: impl FnOnce() -> String) {
        let mut sorts = self.sorts.borrow_mut();

        if sorts.iter().any(|(known, _, _)| known == name) {
            return;
        }

        sorts.push((name.to_string(), signature, body()));
    }

    /// Every sort function asked for.
    pub fn sort_functions(&self, prototypes: &mut Vec<String>) -> String {
        let mut out = String::new();

        for (_, signature, body) in self.sorts.borrow().iter() {
            prototypes.push(format!("{signature};"));
            out.push_str(&format!("{signature}\n{{\n{body}}}\n\n"));
        }

        out
    }
}

/// The body of a sort of whole numbers where they are, a bottom-up merge
/// sort, O(n log n), as stable as the sort by places. Runs of
/// `FIRST_RUN` items are first put in order by moving each item back past
/// the bigger ones before it. Then runs of `width` items are merged in
/// pairs from `from` into `to`, which swap, with `width` doubling each
/// time, between `items` and `room`. An item from the right run goes first
/// only when it's smaller, so items that are the same keep their order.
///
/// Every sum stays within `length`, so no count wraps around even when a
/// list holds as many items as a `croft_length` counts.
fn sort_values_body(c_type: &str) -> String {
    format!(
        "    croft_length width;
    croft_length start;
    croft_length middle;
    croft_length end;
    croft_length left;
    croft_length right;
    croft_length out;
    {c_type} item;
    {c_type} *from;
    {c_type} *to;
    {c_type} *swap;

    for (start = 0; start < length; start = end) {{
        end = length - start > {FIRST_RUN} ? (croft_length) (start + {FIRST_RUN}) : length;

        for (right = (croft_length) (start + 1); right < end; right++) {{
            item = items[right];

            for (left = right; left > start && item < items[left - 1]; left--) {{
                items[left] = items[left - 1];
            }}

            items[left] = item;
        }}
    }}

    from = items;
    to = room;

    for (width = {FIRST_RUN}; width < length; width = width > length - width ? length : (croft_length) (width + width)) {{
        for (start = 0; start < length; start = end) {{
            middle = length - start > width ? (croft_length) (start + width) : length;
            end = length - middle > width ? (croft_length) (middle + width) : length;
            left = start;
            right = middle;

            for (out = start; out < end; out++) {{
                if (right < end && (left == middle || from[right] < from[left])) {{
                    to[out] = from[right++];
                }} else {{
                    to[out] = from[left++];
                }}
            }}
        }}

        swap = from;
        from = to;
        to = swap;
    }}

    if (from != items) {{
        for (out = 0; out < length; out++) {{
            items[out] = from[out];
        }}
    }}
"
    )
}

/// The body of a sort by places: a bottom-up merge sort of the items'
/// places, O(n log n). Runs of `width` places are merged in pairs from
/// `from` into `to`, which then swap, with `width` doubling each time. An
/// item from the right run goes first only when it truly comes first, so
/// items that are the same keep their order. `comes_first` is true when the
/// item at `from[right]` comes before the one at `from[left]`.
///
/// Every sum stays within `length`, so no count wraps around even when a
/// list holds as many items as a `croft_length` counts.
fn sort_order_body(comes_first: &str) -> String {
    format!(
        "    croft_length width;
    croft_length start;
    croft_length middle;
    croft_length end;
    croft_length left;
    croft_length right;
    croft_length out;
    croft_length *from;
    croft_length *to;
    croft_length *swap;

    for (out = 0; out < length; out++) {{
        order[out] = out;
    }}

    from = order;
    to = room;

    for (width = 1; width < length; width = width > length - width ? length : (croft_length) (width + width)) {{
        for (start = 0; start < length; start = end) {{
            middle = length - start > width ? (croft_length) (start + width) : length;
            end = length - middle > width ? (croft_length) (middle + width) : length;
            left = start;
            right = middle;

            for (out = start; out < end; out++) {{
                if (right < end && (left == middle || {comes_first})) {{
                    to[out] = from[right++];
                }} else {{
                    to[out] = from[left++];
                }}
            }}
        }}

        swap = from;
        from = to;
        to = swap;
    }}

    if (from != order) {{
        for (out = 0; out < length; out++) {{
            order[out] = from[out];
        }}
    }}
"
    )
}
