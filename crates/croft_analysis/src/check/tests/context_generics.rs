//! Generic functions used from another context: a template's own names
//! resolve in the context that declares it, and its type arguments come from
//! the caller.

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
