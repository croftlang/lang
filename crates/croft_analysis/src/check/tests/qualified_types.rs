//! Standard types written with their standard context in front: the
//! built-in `Std.Collections.Map<K, V>`, `Std.Collections.Set<T>` and
//! `Std.Numbers.Decimal<N>`, and those written in Croft, such as
//! `Std.Time.Date`. Written in full, a standard name needs no import.

use super::{assert_error, check_files, errors};

/// A context that imports `Map`, `Set` and `Decimal`, with `items` added.
fn shop(items: &str) -> String {
    format!(
        "context Shop {{\n\
         export {{ Box }}\n\
         import {{ Map, Set }} from Std.Collections\n\
         import {{ Decimal }} from Std.Numbers\n\
         value Box<T> {{ item: T  count: Int }}\n\
         {items}\n\
         }}"
    )
}

#[test]
fn takes_a_built_in_standard_type_with_its_context_in_front_wherever_a_type_is_written() {
    let items = "value Stock {\n\
             prices: Std.Collections.Map<String, Std.Numbers.Decimal<2>> where Length(0, 20)\n\
             seen: Std.Collections.Set<Int>\n\
         }\n\
         fn count(items: Std.Collections.Set<Int>): Int = items.length()\n\
         fn single(amount: Int): Std.Collections.Map<String, Int> = [\"a\": amount]\n\
         fn boxed(items: Std.Collections.Set<Int>): Box<Std.Collections.Set<Int>> =\n\
             Box { item: items, count: 1 }\n\
         fn total(): Int = {\n\
             let m: Std.Collections.Map<String, Int> = [\"a\": 5]\n\
             let price: Std.Numbers.Decimal<2> = 1.25\n\
             let stock = Stock { prices: [\"tea\": price], seen: [1, 2] }\n\
             let plain: Box<Set<Int>> = boxed(stock.seen)\n\
             m.get(\"a\").unwrap_or(0) + count(stock.seen) + single(4).length() + plain.count\n\
         }";

    assert_eq!(errors(&shop(items)), Vec::<String>::new());
}

#[test]
fn takes_a_built_in_standard_type_with_its_context_in_front_from_the_domain() {
    let maths = "context Maths {\n\
         export { twin, Box }\n\
         fn twin<T>(item: T): T = item\n\
         value Box<T> { item: T  count: Int }\n\
     }";

    let domain = "domain Program {\n\
         contexts { Maths }\n\
         import { twin, Box } from Maths\n\
         import { Map } from Std.Collections\n\
         calls { Console }\n\
     } = {\n\
         let totals: Box<Std.Collections.Map<String, Int>> = twin(Box { item: [\"a\": 1], count: 1 })\n\
         Console.print(totals.count.to_string())\n\
     }";

    assert_eq!(
        check_files(&[maths, domain]).err().unwrap_or_default(),
        Vec::<String>::new()
    );
}

#[test]
fn takes_a_built_in_standard_type_with_its_context_in_front_without_an_import() {
    let source = "context Shop {\n\
         fn f(seen: Std.Collections.Set<Int>, price: Std.Numbers.Decimal<2>): Int = seen.length()\n\
         fn g(): Int = {\n\
             let m: Std.Collections.Map<String, Int> = [\"a\": 5]\n\
             m.length()\n\
         }\n\
     }";

    assert_eq!(errors(source), Vec::<String>::new());
}

#[test]
fn still_names_the_import_a_plain_built_in_standard_type_needs() {
    assert_error(
        "context Shop {\n fn f(seen: Std.Collections.Set<Int>): Set<Int> = seen\n}",
        "`Set` needs `import { Set } from Std.Collections`",
    );
}

#[test]
fn counts_the_type_arguments_of_a_built_in_standard_type_with_its_context_in_front() {
    assert_error(
        &shop("fn f(prices: Std.Collections.Map<String>): Int = 0"),
        "`Std.Collections.Map` takes 2 type arguments, found 1",
    );

    assert_error(
        &shop("fn f(price: Std.Numbers.Decimal): Int = 0"),
        "`Std.Numbers.Decimal` needs its decimal places, as in `Std.Numbers.Decimal<2>`",
    );
}

#[test]
fn names_the_standard_context_a_built_in_type_is_in() {
    assert_error(
        &shop("fn f(prices: Std.Numbers.Map<String, Int>): Int = 0"),
        "`Std.Numbers` has no type `Map`: it's in `Std.Collections`, so write `Std.Collections.Map`",
    );

    let files = "context Shop {\n fn f(prices: Std.Files.Map<String, Int>): Int = 0\n}";

    assert_error(
        files,
        "`Std.Files` has no type `Map`: it's in `Std.Collections`, so write `Std.Collections.Map`",
    );
}

#[test]
fn names_the_types_a_built_in_standard_context_has() {
    assert_error(
        &shop("fn f(prices: Std.Collections.Mapp<String, Int>): Int = 0"),
        "`Std.Collections` has no type `Mapp`; it has `Map` and `Set`",
    );

    assert_error(
        &shop("fn f(price: Std.Numbers.max): Int = 0"),
        "`Std.Numbers` has no type `max`; it has `Decimal`",
    );

    assert_error(
        &shop("fn f(text: Std.Text.Line): Int = 0"),
        "`Std.Text` has no types",
    );
}

#[test]
fn reports_a_type_it_cannot_find_once_even_with_type_arguments() {
    assert_error(
        &shop("fn f(prices: Shop.Missing<String, Int>): Int = 0"),
        "cannot find a type named `Shop.Missing`",
    );
}

#[test]
fn takes_a_standard_type_written_in_croft_with_its_context_in_front_without_an_import() {
    assert_eq!(
        errors("context Shop {\n fn f(day: Option<Std.Time.Date>): Int = 0\n}"),
        Vec::<String>::new()
    );

    let domain = "domain Program {\n\
         calls { Console }\n\
     } = {\n\
         let failure: Option<Std.Files.FileError> = None\n\
         Console.print(\"ok\")\n\
     }";

    assert_eq!(errors(domain), Vec::<String>::new());
}

#[test]
fn takes_a_standard_type_with_its_context_in_front_when_its_context_imports_something_else_from_there(
) {
    let source = "context Shop {\n\
         import { Time } from Std.Time\n\
         fn f(day: Option<Std.Time.Date>, at: Time): Int = 0\n\
     }";

    assert_eq!(errors(source), Vec::<String>::new());
}

#[test]
fn takes_a_standard_type_with_its_context_in_front_when_another_context_imports_it() {
    let clock = "context Clock {\n\
         import { Date } from Std.Time\n\
         fn f(day: Date): Int = 0\n\
     }";

    let shop = "context Shop {\n fn f(day: Std.Time.Date): Int = 0\n}";

    assert_eq!(
        check_files(&[clock, shop]).err().unwrap_or_default(),
        Vec::<String>::new()
    );
}

#[test]
fn takes_a_standard_error_variant_and_function_with_their_context_in_front() {
    let source = "context Shop {\n\
         fn f(from: Std.Time.Date, to: Std.Time.Date): Int = {\n\
             let failure: Std.Files.FileError = Std.Files.FileError.NotFound\n\
             let day = Std.Time.Date { year: 2024, month: 2, day: 28 }\n\
             Std.Time.days_between(from, Std.Time.add_days(day, 1))\n\
         }\n\
     }";

    assert_eq!(errors(source), Vec::<String>::new());
}

#[test]
fn still_names_the_import_a_plain_standard_name_needs() {
    let source = "context Shop {\n\
         fn f(day: Std.Time.Date): Date = day\n\
     }";

    assert_error(source, "`Date` needs `import { Date } from Std.Time`");
}

#[test]
fn names_the_types_a_standard_context_written_in_croft_has() {
    assert_error(
        "context Shop {\n fn f(day: Std.Time.Datee): Int = 0\n}",
        "`Std.Time` has no type `Datee`; it has `Date` and `Time`",
    );

    assert_error(
        "context Shop {\n fn f(): Int = Std.Time.days_betwen(Std.Time.Date { year: 1, month: 1, day: 1 }, Std.Time.Date { year: 1, month: 1, day: 1 })\n}",
        "can't find `Std.Time.days_betwen` here",
    );

    assert_error(
        "context Shop {\n fn f(): Std.Files.FileError = Std.Files.FileError.NotFond\n}",
        "`Std.Files.FileError` has no variant `NotFond`",
    );
}

#[test]
fn takes_a_standard_type_written_in_croft_with_its_context_in_front_once_imported() {
    let source = "context Shop {\n\
         import { Date as Day, Time } from Std.Time\n\
         fn f(day: Option<Std.Time.Date>, at: Time): Int = 0\n\
         fn g(day: Day): Std.Time.Date = day\n\
     }";

    assert_eq!(errors(source), Vec::<String>::new());
}

#[test]
fn takes_a_standard_type_the_caller_imported_as_a_type_argument() {
    let maths = "context Maths {\n\
         export { twin, Box }\n\
         fn twin<T>(item: T): T = item\n\
         value Box<T> { item: T  count: Int }\n\
     }";

    let domain = "domain Program {\n\
         contexts { Maths }\n\
         import { twin, Box } from Maths\n\
         calls { Console }\n\
     } = {\n\
         let day = Std.Time.Date { year: 2020, month: 1, day: 1 }\n\
         let boxed: Box<Option<Std.Time.Date>> = twin(Box { item: Some(day), count: 2 })\n\
         Console.print(boxed.count.to_string())\n\
     }";

    assert_eq!(
        check_files(&[maths, domain]).err().unwrap_or_default(),
        Vec::<String>::new()
    );
}
