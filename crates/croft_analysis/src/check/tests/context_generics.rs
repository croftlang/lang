//! Generics used from another context: a template's own names resolve in
//! the context that declares it, its type arguments come from the caller,
//! and each instance is one type wherever it's used.

use super::check_files;

/// A context whose exported generic function uses names it doesn't export: a
/// helper, a constant and a value. It exports a generic value too.
const MATHS: &str = "context Maths {\n\
     export { twice, Box }\n\
     const LIMIT: Int = 10\n\
     value Tag { n: Int }\n\
     fn double(n: Int): Int = n * 2\n\
     fn twice<T>(item: T, n: Int where Range(0, LIMIT)): T = {\n\
         let tag = Tag { n: double(n) }\n\
         item\n\
     }\n\
     value Box<T> { item: T  size: Int }\n\
 }";

/// The errors checking `MATHS` reports with a `Shop` context that has `items`.
fn shop_errors(items: &str) -> Vec<String> {
    let shop = format!("context Shop {{\n import {{ twice, Box }} from Maths\n {items}\n}}");

    check_files(&[MATHS, &shop]).err().unwrap_or_default()
}

#[test]
fn lets_a_generic_function_use_its_own_contexts_private_names() {
    assert_eq!(
        shop_errors("fn total(): Bool = twice(true, 4)"),
        Vec::<String>::new()
    );
}

#[test]
fn takes_the_callers_private_type_as_a_type_argument() {
    let items = "value Secret { n: Int }\n\
         fn total(): Int = {\n\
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
        "fn double(n: Int): Int = n * 2",
        "fn double(n: Int): Int = n * 2\n fn peek(secret: Shop.Secret): Int = 1",
    );

    let shop = "context Shop {\n import { twice } from Maths\n value Secret { n: Int }\n fn total(): Secret = twice(Secret { n: 3 }, 4)\n}";

    assert_eq!(
        check_files(&[&maths, shop]).err().unwrap_or_default(),
        vec!["cannot find a type named `Shop.Secret`"]
    );
}

#[test]
fn passes_the_callers_private_type_on_to_a_third_contexts_generic() {
    let util = "context Util {\n export { both }\n fn pair<T>(a: T, b: T): List<T> = [a, b]\n fn both<T>(item: T): List<T> = pair(item, item)\n}";
    let maths = "context Maths {\n export { wrap }\n import { both } from Util\n fn wrap<T>(item: T): List<T> = both(item)\n}";
    let shop = "context Shop {\n import { wrap } from Maths\n enum Kind { Small, Large }\n fn total(): Int = match wrap(Kind.Large).first().unwrap_or(Kind.Small) {\n Kind.Small -> 1\n Kind.Large -> 2\n }\n}";

    assert_eq!(
        check_files(&[util, maths, shop]).err().unwrap_or_default(),
        Vec::<String>::new()
    );
}

/// A context whose exported generic values use names it doesn't export, and
/// a function that makes one of them.
const FRONT: &str = "context Front {\n\
     export { Pair, Box, made }\n\
     const LIMIT: Int = 10\n\
     value Pair<A, B> { first: A  second: B }\n\
     value Box<T> { item: T  count: Int where Range(0, LIMIT) }\n\
     fn made(): Pair<Int, Int> = Pair { first: 3, second: 4 }\n\
 }";

/// The errors checking `FRONT` reports with a `Back` context that has `items`.
fn back_errors(items: &str) -> Vec<String> {
    let back = format!("context Back {{\n import {{ Pair, Box, made }} from Front\n {items}\n}}");

    check_files(&[FRONT, &back]).err().unwrap_or_default()
}

#[test]
fn names_a_generic_value_instance_made_in_another_context() {
    let items = "fn total(): Int = {\n\
             let p: Pair<Int, Int> = made()\n\
             p.first + p.second\n\
         }";

    assert_eq!(back_errors(items), Vec::<String>::new());
}

#[test]
fn lets_a_generic_value_use_its_own_contexts_private_names() {
    let items = "fn total(): Int = {\n\
             let b = Box { item: true, count: 3 }\n\
             b.count\n\
         }";

    assert_eq!(back_errors(items), Vec::<String>::new());
}

#[test]
fn checks_a_generic_values_constraint_against_its_own_contexts_names() {
    let items = "fn total(): Int = Box { item: true, count: 11 }.count";

    assert_eq!(
        back_errors(items),
        vec!["`Box<Bool>` is given `11` for `count`, which breaks `Range(0, LIMIT)`"]
    );
}

#[test]
fn takes_the_callers_private_type_as_a_generic_value_type_argument() {
    let items = "value Secret { n: Int }\n\
         fn total(): Int = {\n\
             let b: Box<Secret> = Box { item: Secret { n: 2 }, count: 3 }\n\
             b.item.n + b.count\n\
         }";

    assert_eq!(back_errors(items), Vec::<String>::new());
}

#[test]
fn nests_a_generic_value_instance_with_the_callers_private_type() {
    let items = "value Secret { n: Int }\n\
         fn total(): Int = {\n\
             let pair = Pair { first: 1, second: Secret { n: 2 } }\n\
             let b: Box<Pair<Int, Secret>> = Box { item: pair, count: 3 }\n\
             sum(b)\n\
         }\n\
         fn sum(b: Box<Pair<Int, Secret>>): Int = b.item.first + b.item.second.n + b.count";

    assert_eq!(back_errors(items), Vec::<String>::new());
}

#[test]
fn makes_one_instance_for_every_context_and_the_domain() {
    let middle = "context Middle {\n\
         export { swap }\n\
         import { Pair } from Front\n\
         fn swap(p: Pair<Int, Int>): Pair<Int, Int> = Pair { first: p.second, second: p.first }\n\
     }";

    let back = "context Back {\n\
         export { total }\n\
         import { Pair, made } from Front\n\
         import { swap } from Middle\n\
         fn total(): Int = {\n\
             let p: Pair<Int, Int> = swap(made())\n\
             p.first\n\
         }\n\
     }";

    let domain = "domain Program {\n\
         contexts {\n Middle uses Front\n Back uses Middle\n Back uses Front\n }\n\
         import { Pair, made } from Front\n\
         import { swap } from Middle\n\
         import { total } from Back\n\
         calls { Console }\n\
     } = {\n\
         let p: Pair<Int, Int> = swap(Pair { first: total(), second: 1 })\n\
         Console.print(p.first.to_string())\n\
     }";

    let program =
        check_files(&[FRONT, middle, back, domain]).unwrap_or_else(|errors| panic!("{errors:?}"));

    let made: Vec<&str> = (program.instances.iter())
        .filter(|request| request.name() == "Pair<Int, Int>")
        .map(|request| request.context.as_str())
        .collect();

    assert_eq!(made, vec!["Front"]);
}

/// A context names its own private type, and the template, with their
/// contexts in front, as type arguments of an instance made in another.
#[test]
fn names_the_callers_own_type_with_its_context_in_front_as_a_type_argument() {
    let items = "value Secret { n: Int }\n\
         fn total(): Int = {\n\
             let b: Front.Box<Back.Secret> = Box { item: Back.Secret { n: 2 }, count: 3 }\n\
             let p: Pair<Back.Secret, Int> = Pair { first: b.item, second: 1 }\n\
             p.first.n + b.count\n\
         }";

    assert_eq!(back_errors(items), Vec::<String>::new());
}

/// An instance with the caller's private type is copied, listed, compared
/// and kept in the caller's own aggregate.
#[test]
fn keeps_an_instance_of_the_callers_private_type_in_its_aggregate() {
    let items = "value Secret { n: Int }\n\
         identity HolderId for Holder: Int\n\
         aggregate Holder {\n\
             id: HolderId\n\
             held: Box<Secret>\n\
             factory Make(id: HolderId, held: Box<Secret>) = Holder { id, held }\n\
         }\n\
         fn total(): Int = {\n\
             let b = Box { item: Secret { n: 2 }, count: 3 }\n\
             let changed = b with { count: 4 }\n\
             let boxes = [b, changed]\n\
             match Holder.Make(id: 1, held: changed) {\n\
                 Ok(holder) -> holder.held.count + boxes.count(i -> i == b)\n\
                 Err(error) -> 0\n\
             }\n\
         }";

    assert_eq!(back_errors(items), Vec::<String>::new());
}

/// A context reads an instance it's given by another without importing the
/// template or its type arguments, since it never writes them.
#[test]
fn reads_an_instance_it_is_given_without_importing_its_types() {
    let middle = "context Middle {\n\
         export { given }\n\
         import { Box } from Front\n\
         import { Map } from Std.Collections\n\
         value Secret { n: Int }\n\
         fn given(): Box<Map<String, Secret>> = Box { item: [\"a\": Secret { n: 2 }], count: 1 }\n\
     }";

    let top = "context Top {\n\
         import { given } from Middle\n\
         fn total(): Int = given().item.get(\"a\").map(s -> s.n).unwrap_or(0) + given().count\n\
     }";

    assert_eq!(
        check_files(&[FRONT, middle, top]).err().unwrap_or_default(),
        Vec::<String>::new()
    );
}

/// A context that takes standard types as generic type arguments, to
/// functions and values of its own, with `items` added.
fn standard_errors(items: &str) -> Vec<String> {
    let shop = format!(
        "context Shop {{\n\
         export {{ kind }}\n\
         import {{ FileError }} from Std.Files\n\
         import {{ Date }} from Std.Time\n\
         import {{ Map }} from Std.Collections\n\
         fn twin<T>(item: T): T = item\n\
         value Box<T> {{ item: T  count: Int }}\n\
         {items}\n\
         }}"
    );

    check_files(&[&shop]).err().unwrap_or_default()
}

#[test]
fn takes_a_standard_type_as_a_generic_functions_type_argument() {
    let items = "fn kind(): Int = {\n\
             let e = twin(FileError.NotFound)\n\
             let d = twin(Date { year: 2026, month: 12, day: 1 })\n\
             d.day\n\
         }";

    assert_eq!(standard_errors(items), Vec::<String>::new());
}

#[test]
fn takes_a_standard_type_as_a_generic_values_type_argument() {
    let items = "fn kind(): Int = {\n\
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
    let maths = "context Maths {\n\
         export { twin, Box }\n\
         fn twin<T>(item: T): T = item\n\
         value Box<T> { item: T  count: Int }\n\
     }";

    let domain = "domain Program {\n\
         contexts { Maths }\n\
         import { twin, Box } from Maths\n\
         import { FileError } from Std.Files\n\
         import { Set } from Std.Collections\n\
         import { Decimal } from Std.Numbers\n\
         calls { Console }\n\
     } = {\n\
         let e = twin(FileError.NotFound)\n\
         let b: Box<Option<FileError>> = twin(Box { item: Some(e), count: 1 })\n\
         let errors: Set<FileError> = []\n\
         let held = twin(Box { item: errors, count: 2 })\n\
         let price: Decimal<2> = twin(1.25)\n\
         Console.print((b.count + held.count).to_string())\n\
     }";

    assert_eq!(
        check_files(&[maths, domain]).err().unwrap_or_default(),
        Vec::<String>::new()
    );
}

#[test]
fn places_a_worked_out_type_argument_at_the_use_that_works_it_out() {
    let items = "fn kind(): Int = {\n\
             let e = twin(FileError.NotFound)\n\
             let b = Box { item: e, count: 1 }\n\
             b.count\n\
         }";

    let shop = format!(
        "context Shop {{\n\
         import {{ FileError }} from Std.Files\n\
         fn twin<T>(item: T): T = item\n\
         value Box<T> {{ item: T  count: Int }}\n\
         {items}\n\
         }}"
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
            ("Std".to_string(), 6, 0),
            ("Files".to_string(), 6, 0),
            ("FileError".to_string(), 6, 0),
            ("Std".to_string(), 7, 0),
            ("Files".to_string(), 7, 0),
            ("FileError".to_string(), 7, 0),
        ]
    );
}

#[test]
fn still_asks_a_template_to_import_what_it_writes_itself() {
    let maths = "context Maths {\n\
         export { keep }\n\
         fn keep<T>(item: T, seen: Set<Int>): T = item\n\
     }";

    let domain = "domain Program {\n\
         contexts { Maths }\n\
         import { keep } from Maths\n\
         import { Set } from Std.Collections\n\
         calls { Console }\n\
     } = {\n\
         let seen: Set<Int> = [1]\n\
         Console.print(keep(seen, seen).length().to_string())\n\
     }";

    assert_eq!(
        check_files(&[maths, domain]).err().unwrap_or_default(),
        vec!["`Set` needs `import { Set } from Std.Collections`"]
    );
}

#[test]
fn names_a_standard_type_with_its_context_in_front() {
    let source = "domain Program {\n\
         import { FileError } from Std.Files\n\
         calls { Console }\n\
     } = {\n\
         let e: Std.Files.FileError = Std.Files.FileError.NotFound\n\
         Console.print(\"ok\")\n\
     }";

    assert_eq!(
        check_files(&[source]).err().unwrap_or_default(),
        Vec::<String>::new()
    );
}
