//! Generics used from another context: a template's own names resolve in
//! the context that declares it, its type arguments come from the caller,
//! and each instance is one type wherever it's used.

use super::check_files;

/// A context whose exported generic function uses names it doesn't export: a
/// helper, a constant and a value. It exports a generic value too.
const MATHS: &str = "module maths\n\
     const LIMIT: Int = 10\n\
     struct Tag { n: Int }\n\
     fn double(n: Int): Int { n * 2 }\n\
     @export\nfn twice<T>(item: T, n: Int & Range(0, LIMIT)): T {\n\
         let tag = Tag { n: double(n) }\n\
         item\n\
     }\n\
     @export\nstruct Box<T> { item: T, size: Int }\n\
 ";

/// The errors checking `MATHS` reports with a `Shop` context that has `items`.
fn shop_errors(items: &str) -> Vec<String> {
    let shop = format!("module shop\nimport {{ twice, Box }} from maths\n{items}\n");

    check_files(&[MATHS, &shop]).err().unwrap_or_default()
}

#[test]
fn lets_a_generic_function_use_its_own_contexts_private_names() {
    assert_eq!(
        shop_errors("fn total(): Bool { twice(true, 4) }"),
        Vec::<String>::new()
    );
}

#[test]
fn takes_the_callers_private_type_as_a_type_argument() {
    let items = "struct Secret { n: Int }\n\
         fn total(): Int {\n\
             let secret = twice(Secret { n: 3 }, 4)\n\
             let box: Box<Secret> = Box { item: secret, size: 2 }\n\
             let boxed = twice(box, 1)\n\
             boxed.item.n + boxed.size\n\
         }";

    assert_eq!(shop_errors(items), Vec::<String>::new());
}

#[test]
fn keeps_the_callers_private_type_from_the_rest_of_the_template_context() {
    let maths = MATHS.replace(
        "fn double(n: Int): Int { n * 2 }",
        "fn double(n: Int): Int { n * 2 }\n fn peek(secret: shop.Secret): Int { 1 }",
    );

    let shop = "module shop\nimport { twice } from maths\nstruct Secret { n: Int }\nfn total(): Secret { twice(Secret { n: 3 }, 4) }\n";

    assert_eq!(
        check_files(&[&maths, shop]).err().unwrap_or_default(),
        vec!["can't find a type named `shop.Secret`"]
    );
}

#[test]
fn passes_the_callers_private_type_on_to_a_third_contexts_generic() {
    let util = "module util\nfn pair<T>(a: T, b: T): List<T> { [a, b] }\n@export\nfn both<T>(item: T): List<T> { pair(item, item) }\n";
    let maths = "module maths\nimport { both } from util\n@export\nfn wrap<T>(item: T): List<T> { both(item) }\n";
    let shop = "module shop\nimport { wrap } from maths\nenum Kind { Small, Large }\nfn total(): Int {\n  match wrap(Kind.Large).first().unwrap_or(Kind.Small) {\n  Kind.Small -> 1\n  Kind.Large -> 2\n  }\n}\n";

    assert_eq!(
        check_files(&[util, maths, shop]).err().unwrap_or_default(),
        Vec::<String>::new()
    );
}

/// A context whose exported generic values use names it doesn't export, and
/// a function that makes one of them.
const FRONT: &str = "module front\n\
     const LIMIT: Int = 10\n\
     @export\nstruct Pair<A, B> { first: A, second: B }\n\
     @export\nstruct Box<T> { item: T, count: Int & Range(0, LIMIT) }\n\
     @export\nfn made(): Pair<Int, Int> { Pair { first: 3, second: 4 } }\n\
 ";

/// The errors checking `FRONT` reports with a `Back` context that has `items`.
fn back_errors(items: &str) -> Vec<String> {
    let back = format!("module back\nimport {{ Pair, Box, made }} from front\n{items}\n");

    check_files(&[FRONT, &back]).err().unwrap_or_default()
}

#[test]
fn names_a_generic_value_instance_made_in_another_context() {
    let items = "fn total(): Int {\n\
             let p: Pair<Int, Int> = made()\n\
             p.first + p.second\n\
         }";

    assert_eq!(back_errors(items), Vec::<String>::new());
}

#[test]
fn lets_a_generic_value_use_its_own_contexts_private_names() {
    let items = "fn total(): Int {\n\
             let b = Box { item: true, count: 3 }\n\
             b.count\n\
         }";

    assert_eq!(back_errors(items), Vec::<String>::new());
}

#[test]
fn checks_a_generic_values_constraint_against_its_own_contexts_names() {
    let items = "fn total(): Int { Box { item: true, count: 11 }.count }";

    assert_eq!(
        back_errors(items),
        vec!["`Box<Bool>` is given `11` for `count`, which breaks `Range(0, LIMIT)`"]
    );
}

#[test]
fn takes_the_callers_private_type_as_a_generic_value_type_argument() {
    let items = "struct Secret { n: Int }\n\
         fn total(): Int {\n\
             let b: Box<Secret> = Box { item: Secret { n: 2 }, count: 3 }\n\
             b.item.n + b.count\n\
         }";

    assert_eq!(back_errors(items), Vec::<String>::new());
}

#[test]
fn nests_a_generic_value_instance_with_the_callers_private_type() {
    let items = "struct Secret { n: Int }\n\
         fn total(): Int {\n\
             let pair = Pair { first: 1, second: Secret { n: 2 } }\n\
             let b: Box<Pair<Int, Secret>> = Box { item: pair, count: 3 }\n\
             sum(b)\n\
         }\n\
         fn sum(b: Box<Pair<Int, Secret>>): Int { b.item.first + b.item.second.n + b.count }";

    assert_eq!(back_errors(items), Vec::<String>::new());
}

#[test]
fn makes_one_instance_for_every_context_and_the_domain() {
    let middle = "module middle\n\
         import { Pair } from front\n\
         @export\nfn swap(p: Pair<Int, Int>): Pair<Int, Int> { Pair { first: p.second, second: p.first } }\n\
     ";

    let back = "module back\n\
         import { Pair, made } from front\n\
         import { swap } from middle\n\
         @export\nfn total(): Int {\n\
             let p: Pair<Int, Int> = swap(made())\n\
             p.first\n\
         }\n\
     ";

    let main = "module program\nimport { Pair, made } from front\nimport { swap } from middle\nimport { total } from back\nimport { print } from std.console\n@io\nfn run(): Unit {\n\
         let p: Pair<Int, Int> = swap(Pair { first: total(), second: 1 })\n\
         print(p.first.to_string())\n\
     } \n";

    let program =
        check_files(&[FRONT, middle, back, main]).unwrap_or_else(|errors| panic!("{errors:?}"));

    let made: Vec<&str> = (program.instances.iter())
        .filter(|request| request.name() == "Pair<Int, Int>")
        .map(|request| request.context.as_str())
        .collect();

    assert_eq!(made, vec!["front"]);
}

/// A context names its own private type, and the template, with their
/// contexts in front, as type arguments of an instance made in another.
#[test]
fn names_the_callers_own_type_with_its_context_in_front_as_a_type_argument() {
    let items = "struct Secret { n: Int }\n\
         fn total(): Int {\n\
             let b: front.Box<back.Secret> = Box { item: back.Secret { n: 2 }, count: 3 }\n\
             let p: Pair<back.Secret, Int> = Pair { first: b.item, second: 1 }\n\
             p.first.n + b.count\n\
         }";

    assert_eq!(back_errors(items), Vec::<String>::new());
}

/// An instance with the caller's private type is copied, listed, compared
/// and kept in a value of the caller's own.
#[test]
fn keeps_an_instance_of_the_callers_private_type_in_its_value() {
    let items = "struct Secret { n: Int }\n\
         struct HolderId: Int\n\
         struct Holder {\n\
             id: HolderId\n\
             held: Box<Secret>\n\
         }\n\
         fn total(): Int {\n\
             let b = Box { item: Secret { n: 2 }, count: 3 }\n\
             let changed = { ..b, count: 4 }\n\
             let boxes = [b, changed]\n\
             let holder = Holder { id: 1, held: changed }\n\
             holder.held.count + boxes.count(i -> i == b)\n\
         }";

    assert_eq!(back_errors(items), Vec::<String>::new());
}

/// A context reads an instance it's given by another without importing the
/// template or its type arguments, since it never writes them.
#[test]
fn reads_an_instance_it_is_given_without_importing_its_types() {
    let middle = "module middle\n\
         import { Box } from front\n\
         import { Map } from std.collections\n\
         @export\nstruct Secret { n: Int }\n\
         @export\nfn given(): Box<Map<String, Secret>> { Box { item: [\"a\": Secret { n: 2 }], count: 1 } }\n\
     ";

    let top = "module top\n\
         import { given } from middle\n\
         fn total(): Int { given().item.get(\"a\").map(s -> s.n).unwrap_or(0) + given().count }\n\
     ";

    assert_eq!(
        check_files(&[FRONT, middle, top]).err().unwrap_or_default(),
        Vec::<String>::new()
    );
}

/// A context that takes standard types as generic type arguments, to
/// functions and values of its own, with `items` added.
fn standard_errors(items: &str) -> Vec<String> {
    let shop = format!(
        "module shop\n\
         import {{ FileError }} from std.files\n\
         import {{ Date }} from std.time\n\
         import {{ Map }} from std.collections\n\
         fn twin<T>(item: T): T {{ item }}\n\
         struct Box<T> {{ item: T, count: Int }}\n\
         {items}\n\
         "
    );

    check_files(&[&shop]).err().unwrap_or_default()
}

#[test]
fn takes_a_standard_type_as_a_generic_functions_type_argument() {
    let items = "fn kind(): Int {\n\
             let e = twin(FileError.NotFound)\n\
             let d = twin(Date { year: 2026, month: 12, day: 1 })\n\
             d.day\n\
         }";

    assert_eq!(standard_errors(items), Vec::<String>::new());
}

#[test]
fn takes_a_standard_type_as_a_generic_values_type_argument() {
    let items = "fn kind(): Int {\n\
             let b: Box<FileError> = Box { item: FileError.NotFound, count: 1 }\n\
             let nested: Box<Option<FileError>> = Box { item: Some(FileError.NoRoom), count: 2 }\n\
             let dates = Box { item: [Date { year: 2026, month: 12, day: 1 }], count: 3 }\n\
             let map: Map<String, Date> = [:]\n\
             let held = twin(Box { item: map, count: 4 })\n\
             b.count + nested.count + dates.count + held.count\n\
         }";

    assert_eq!(standard_errors(items), Vec::<String>::new());
}

#[test]
fn takes_a_standard_type_as_a_type_argument_from_the_domain() {
    let maths = "module maths\n\
         @export\n\
         fn twin<T>(item: T): T { item }\n\
         @export\nstruct Box<T> { item: T, count: Int }\n\
     ";

    let main = "module program\nimport { twin, Box } from maths\nimport { FileError } from std.files\nimport { Set } from std.collections\nimport { Decimal } from std.numbers\nimport { print } from std.console\n@io\nfn run(): Unit {\n\
         let e = twin(FileError.NotFound)\n\
         let b: Box<Option<FileError>> = twin(Box { item: Some(e), count: 1 })\n\
         let errors: Set<FileError> = []\n\
         let held = twin(Box { item: errors, count: 2 })\n\
         let price: Decimal<2> = twin(1.25)\n\
         print((b.count + held.count).to_string())\n\
     } \n";

    assert_eq!(
        check_files(&[maths, main]).err().unwrap_or_default(),
        Vec::<String>::new()
    );
}

#[test]
fn places_a_worked_out_type_argument_at_the_use_that_works_it_out() {
    let items = "fn kind(): Int {\n\
             let e = twin(FileError.NotFound)\n\
             let b = Box { item: e, count: 1 }\n\
             b.count\n\
         }";

    let shop = format!(
        "module shop\n\
         import {{ FileError }} from std.files\n\
         fn twin<T>(item: T): T {{ item }}\n\
         struct Box<T> {{ item: T, count: Int }}\n\
         {items}\n\
         "
    );

    let program = check_files(&[&shop]).unwrap_or_else(|errors| panic!("{errors:?}"));

    let placed: Vec<(String, u32, u32)> = (program.instances.iter())
        .flat_map(|request| &request.arguments[0].path.segments)
        .map(|segment| {
            (
                segment.name.clone(),
                segment.span.line,
                segment.span.source.0,
            )
        })
        .collect();

    assert_eq!(
        placed,
        vec![
            ("std".to_string(), 6, 0),
            ("files".to_string(), 6, 0),
            ("FileError".to_string(), 6, 0),
            ("std".to_string(), 7, 0),
            ("files".to_string(), 7, 0),
            ("FileError".to_string(), 7, 0),
        ]
    );
}

#[test]
fn still_asks_a_template_to_import_what_it_writes_itself() {
    let maths = "module maths\n\
         @export\n\
         fn keep<T>(item: T, seen: Set<Int>): T { item }\n\
     ";

    let main = "module program\nimport { keep } from maths\nimport { Set } from std.collections\nimport { print } from std.console\n@io\nfn run(): Unit {\n\
         let seen: Set<Int> = [1]\n\
         print(keep(seen, seen).length().to_string())\n\
     } \n";

    assert_eq!(
        check_files(&[maths, main]).err().unwrap_or_default(),
        vec!["`Set` needs `import { Set } from std.collections`"]
    );
}

#[test]
fn names_a_standard_type_with_its_context_in_front() {
    let source = "module program\nimport { FileError } from std.files\nimport { print } from std.console\n@io\nfn run(): Unit {\n\
         let e: std.files.FileError = std.files.FileError.NotFound\n\
         print(\"ok\")\n\
     } \n";

    assert_eq!(
        check_files(&[source]).err().unwrap_or_default(),
        Vec::<String>::new()
    );
}
