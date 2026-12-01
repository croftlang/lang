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
    let shop = "context Shop {\n import { wrap } from Maths\n enum Kind { Small, Large }\n fn total(): Int = match wrap(Kind.Large).first.unwrap_or(Kind.Small) {\n Kind.Small -> 1\n Kind.Large -> 2\n }\n}";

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
         contexts {\n Front -> Middle\n Middle -> Back\n Front -> Back\n }\n\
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
