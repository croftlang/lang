//! Generic values and functions: instances filled with types from another
//! context, and what's reported when a type argument can't be worked out.

use super::{check_files, errors};

/// A context that exports a value and an enum for another to fill generics with.
const WARD: &str = "context Ward {\n export { Beds, Room }\n value Beds { count: Int }\n enum Room {\n Single\n Shared(beds: Int)\n }\n}";

/// A context that fills its own generic values with `WARD`'s types, then
/// runs `body` in a function that gives back an `Int`.
fn front(body: &str) -> String {
    format!(
        "context Front {{\n export {{ beds, made, total, Pair }}\n import {{ Beds, Room }} from Ward\n \
         value Pair<A, B> {{ first: A  second: B }}\n \
         value Box<T> {{ item: T }}\n \
         fn made(count: Int): Pair<Beds, Int> = Pair {{ first: Beds {{ count: count }}, second: 1 }}\n \
         fn total(pair: Pair<Beds, Int>): Int = pair.first.count + pair.second\n \
         fn beds(): Int = {{\n{body}\n}}\n}}"
    )
}

/// The errors checking `WARD` and `front(body)` reports.
fn front_errors(body: &str) -> Vec<String> {
    check_files(&[WARD, &front(body)]).err().unwrap_or_default()
}

#[test]
fn reads_the_fields_of_an_instance_filled_with_an_imported_type() {
    let body = "let pair = Pair { first: Beds { count: 3 }, second: 1 }\n pair.first.count";

    assert_eq!(front_errors(body), Vec::<String>::new());
}

#[test]
fn names_one_instance_whether_its_type_arguments_are_written_or_worked_out() {
    let body = "let written: Pair<Beds, Int> = Pair { first: Beds { count: 3 }, second: 1 }\n \
                let maybe: Option<Pair<Beds, Int>> = Some(Pair { first: Beds { count: 4 }, second: 1 })\n \
                total(written) + total(made(2)) + maybe.unwrap_or(written).second";

    assert_eq!(front_errors(body), Vec::<String>::new());
}

#[test]
fn copies_matches_and_nests_instances_filled_with_imported_types() {
    let body = "let pair = Pair { first: Beds { count: 3 }, second: Room.Shared(beds: 2) }\n \
                let changed = pair with { first: Beds { count: 4 } }\n \
                let boxed: Box<Pair<Beds, Room>> = Box { item: changed }\n \
                match boxed.item.second {\n Single -> 1\n Shared(beds) -> beds + boxed.item.first.count\n }";

    assert_eq!(front_errors(body), Vec::<String>::new());
}

#[test]
fn passes_instances_filled_with_imported_types_between_contexts() {
    let back = "context Back {\n export { counted }\n import { made, total } from Front\n fn counted(): Int = {\n let pair = made(2)\n total(pair) + pair.first.count\n }\n}";

    let hospital = "domain Hospital {\n contexts { Front uses Ward, Back uses Front }\n import { Pair } from Front\n import { Beds } from Ward\n} = {\n let pair: Pair<Beds, Int> = Pair { first: Beds { count: 7 }, second: 1 }\n Unit\n}";

    let checked = check_files(&[WARD, &front("1"), back, hospital]);

    assert_eq!(checked.err().unwrap_or_default(), Vec::<String>::new());
}

#[test]
fn reports_an_unknown_value_given_to_a_generic_once() {
    let source = "context Shop {\n value Pair<A, B> { first: A  second: B }\n fn same<T>(item: T): T = item\n \
                  fn f(): Int = {\n let pair = Pair { first: nope, second: 1 }\n let other = same(nope)\n 1\n }\n}";

    assert_eq!(
        errors(source),
        vec!["can't find `nope` here", "can't find `nope` here"]
    );
}

#[test]
fn reports_an_unknown_type_argument_once() {
    let source = "context Shop {\n value Pair<A, B> { first: A  second: B }\n \
                  fn f(): Int = {\n let pair: Pair<Nope, Int> = Pair { first: 1, second: 1 }\n \
                  let other = Pair { first: pair, second: 1 }\n 1\n }\n}";

    assert_eq!(errors(source), vec!["cannot find a type named `Nope`"]);
}

#[test]
fn reports_an_imported_type_argument_the_instance_cant_take() {
    let body = "let held: Held<Beds> = Held { held: Ok(1) }\n 1";
    let front = front(body).replace(
        "value Box<T>",
        "value Held<E> { held: Result<Int, E> }\n value Box<T>",
    );

    assert_eq!(
        check_files(&[WARD, &front]).err().unwrap_or_default(),
        vec!["`Ward.Beds` isn't an error, so it can't be the error side of a `Result`"]
    );
}

/// A generic value written in a body with too few or too many type
/// arguments is reported there, and makes no instance, which would report
/// its template's own type parameters instead.
#[test]
fn reports_the_type_arguments_a_let_leaves_out_where_its_written() {
    let body = "let none: Box = Box { item: 3 }\n none.item";

    assert_eq!(
        front_errors(body),
        vec!["`Box` takes 1 type arguments, for `Box<T>`, found 0"]
    );

    let body = "let two: Box<Int, Int> = Box { item: 3 }\n two.item";

    assert_eq!(
        front_errors(body),
        vec!["`Box` takes 1 type arguments, for `Box<T>`, found 2"]
    );
}

/// Instances that ask for instances without end are reported where the
/// template asks for the next one, never at the top of the file.
#[test]
fn reports_instances_without_end_where_the_template_asks_for_them() {
    let source = "context Lib {\n\
         value Box<T> { item: T }\n\
         fn grow<T>(x: T, n: Int): Int = {\n\
             if n == 0 {\n\
                 0\n\
             }\n\
             grow(Box { item: x }, n - 1)\n\
         }\n\
         fn run(): Int = grow(1, 3)\n\
     }";

    let file = croft_syntax::parse(source, croft_syntax::SourceId(0)).expect("valid syntax");
    let errors = crate::check::check(vec![file], None)
        .err()
        .unwrap_or_default();

    let found: Vec<(String, u32)> = (errors.iter())
        .map(|error| (error.message.clone(), error.span.line))
        .collect();

    assert_eq!(
        found,
        vec![(
            "generic types and functions ask for instances without end, such as `grow<Box<Box<Box<Box<Box<Box<Box<Box<Box<Int>>>>>>>>>>`"
                .to_string(),
            7
        )]
    );
}

/// A context whose `run` takes `Pair` written `depth` levels deep by hand.
fn written_pairs(depth: usize) -> String {
    let ty = format!("{}Int{}", "Pair<".repeat(depth), ">".repeat(depth));

    format!("context Lib {{\n  value Pair<T> {{ a: T  b: T }}\n  fn run(p: {ty}): Int = 1\n}}")
}

/// A type written by hand ends however deep it's nested, so it's never
/// taken to ask for instances without end.
#[test]
fn accepts_an_instance_written_deep_by_hand() {
    assert_eq!(errors(&written_pairs(24)), Vec::<String>::new());
}

/// A chain of generic functions, each calling the next, makes one instance
/// each and ends, however long it is.
#[test]
fn accepts_a_long_chain_of_generic_functions() {
    let mut source = String::from("context Lib {\n");

    for step in 1..=12 {
        source.push_str(&format!(
            "  fn step{step}<T>(x: T): T = step{}(x)\n",
            step + 1
        ));
    }

    source.push_str("  fn step13<T>(x: T): T = x\n  fn run(): Int = step1(5)\n}");

    assert_eq!(errors(&source), Vec::<String>::new());
}

/// An instance that asks for a bigger instance of its own template only a
/// few times, and then for the same one again, ends: the only mistake left
/// is the instance that calls itself.
#[test]
fn ends_an_instance_that_asks_for_a_bigger_one_once() {
    let source = "context Lib {\n\
                  value Box<T> { item: T }\n\
                  fn wrap<T>(x: T, n: Int): Int = {\n\
                      if n == 0 {\n\
                          0\n\
                      }\n\
                      wrap(Box { item: 1 }, n - 1)\n\
                  }\n\
                  fn run(): Int = wrap(true, 3)\n\
                  }";

    assert_eq!(
        errors(source),
        vec![
            "function `wrap<Box<Int>>` calls itself, so the stack it needs has no known size, \
             and every program's stack needs one; use a loop instead"
                .to_string()
        ],
    );
}

/// Instances that ask for bigger ones of their own kind through another
/// template, or through a field, still don't end.
#[test]
fn reports_instances_without_end_through_another_template_or_a_field() {
    let through_another = "context Lib {\n\
                           value Box<T> { item: T }\n\
                           fn ping<T>(x: T, n: Int): Int = {\n\
                               if n == 0 {\n\
                                   0\n\
                               }\n\
                               pong(Box { item: x }, n - 1)\n\
                           }\n\
                           fn pong<T>(x: T, n: Int): Int = ping(x, n)\n\
                           fn run(): Int = ping(1, 3)\n\
                           }";

    let through_a_field = "context Lib {\n\
                           value Box<T> { item: T }\n\
                           value Chain<T> { item: T  next: Option<Chain<Box<T>>> }\n\
                           fn run(chain: Chain<Int>): Int = chain.item\n\
                           }";

    for source in [through_another, through_a_field] {
        let found = errors(source);

        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].contains("ask for instances without end"),
            "{found:?}"
        );
    }
}
