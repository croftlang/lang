//! Standard types written with their standard context in front: the
//! built-in `Std.Collections.Map<K, V>`, `Std.Collections.Set<T>` and
//! `Std.Numbers.Decimal<N>`, and those written in Croft, such as
//! `Std.Time.Date`. Written in full, a standard name needs no import.

use super::{assert_error, check_files, errors};

/// A context that imports `Map`, `Set` and `Decimal`, with `items` added.
fn shop(items: &str) -> String {
    format!(
        "module shop\n\
         import {{ Map, Set }} from std.collections\n\
         import {{ Decimal }} from std.numbers\n\
         @export\nstruct Box<T> {{ item: T, count: Int }}\n\
         {items}\n\
         "
    )
}

#[test]
fn takes_a_built_in_standard_type_with_its_context_in_front_wherever_a_type_is_written() {
    let items = "struct Stock {\n\
             prices: std.collections.Map<String & Length(0, 32), std.numbers.Decimal<2>> & Length(0, 20)\n\
             seen: std.collections.Set<Int> & Length(0, 16)\n\
         }\n\
         fn count(items: std.collections.Set<Int>): Int { items.length() }\n\
         fn single(amount: Int): std.collections.Map<String, Int> { [\"a\": amount] }\n\
         fn boxed(items: std.collections.Set<Int>): Box<std.collections.Set<Int>> {\n\
             Box { item: items, count: 1 }\n\
         }\nfn total(): Int {\n\
             let m: std.collections.Map<String, Int> = [\"a\": 5]\n\
             let price: std.numbers.Decimal<2> = 1.25\n\
             let stock = Stock { prices: [\"tea\": price], seen: [1, 2] }\n\
             let plain: Box<Set<Int>> = boxed(stock.seen)\n\
             m.get(\"a\").unwrap_or(0) + count(stock.seen) + single(4).length() + plain.count\n\
         }";

    assert_eq!(errors(&shop(items)), Vec::<String>::new());
}

#[test]
fn takes_a_built_in_standard_type_with_its_context_in_front_from_the_domain() {
    let maths = "module maths\n\
         @export\n\
         fn twin<T>(item: T): T { item }\n\
         @export\nstruct Box<T> { item: T, count: Int }\n\
     ";

    let main = "module program\nimport { twin, Box } from maths\nimport { Map } from std.collections\nimport { print } from std.console\n@io\nfn run(): Unit {\n\
         let totals: Box<std.collections.Map<String, Int>> = twin(Box { item: [\"a\": 1], count: 1 })\n\
         print(totals.count.to_string())\n\
     } \n";

    assert_eq!(
        check_files(&[maths, main]).err().unwrap_or_default(),
        Vec::<String>::new()
    );
}

#[test]
fn takes_a_built_in_standard_type_with_its_context_in_front_without_an_import() {
    let source = "module shop\n\
         fn f(seen: std.collections.Set<Int>, price: std.numbers.Decimal<2>): Int { seen.length() }\n\
         fn g(): Int {\n\
             let m: std.collections.Map<String, Int> = [\"a\": 5]\n\
             m.length()\n\
         }\n\
     ";

    assert_eq!(errors(source), Vec::<String>::new());
}

#[test]
fn still_names_the_import_a_plain_built_in_standard_type_needs() {
    assert_error(
        "module shop\nfn f(seen: std.collections.Set<Int>): Set<Int> { seen }\n",
        "`Set` needs `import { Set } from std.collections`",
    );
}

#[test]
fn counts_the_type_arguments_of_a_built_in_standard_type_with_its_context_in_front() {
    assert_error(
        &shop("fn f(prices: std.collections.Map<String>): Int { 0 }"),
        "`std.collections.Map` takes 2 type arguments, found 1",
    );

    assert_error(
        &shop("fn f(price: std.numbers.Decimal): Int { 0 }"),
        "`std.numbers.Decimal` needs its decimal places, as in `std.numbers.Decimal<2>`",
    );
}

#[test]
fn names_the_standard_context_a_built_in_type_is_in() {
    assert_error(
        &shop("fn f(prices: std.numbers.Map<String, Int>): Int { 0 }"),
        "`std.numbers` has no type `Map`: it's in `std.collections`, so write `std.collections.Map`",
    );

    let files = "module shop\nfn f(prices: std.files.Map<String, Int>): Int { 0 }\n";

    assert_error(
        files,
        "`std.files` has no type `Map`: it's in `std.collections`, so write `std.collections.Map`",
    );
}

#[test]
fn names_the_types_a_built_in_standard_context_has() {
    assert_error(
        &shop("fn f(prices: std.collections.Mapp<String, Int>): Int { 0 }"),
        "`std.collections` has no type `Mapp`; it has `Map` and `Set`",
    );

    assert_error(
        &shop("fn f(price: std.numbers.max): Int { 0 }"),
        "`std.numbers` has no type `max`; it has `Decimal`",
    );

    assert_error(
        &shop("fn f(text: std.text.Line): Int { 0 }"),
        "`std.text` has no types",
    );
}

#[test]
fn reports_a_type_it_cannot_find_once_even_with_type_arguments() {
    assert_error(
        &shop("fn f(prices: shop.Missing<String, Int>): Int { 0 }"),
        "can't find a type named `shop.Missing`",
    );
}

#[test]
fn takes_a_standard_type_written_in_croft_with_its_context_in_front_without_an_import() {
    assert_eq!(
        errors("module shop\nfn f(day: Option<std.time.Date>): Int { 0 }\n"),
        Vec::<String>::new()
    );

    let main = "module program\n\nimport { print } from std.console\n@io\nfn run(): Unit {\n\
         let failure: Option<std.files.FileError> = None\n\
         print(\"ok\")\n\
     } \n";

    assert_eq!(errors(main), Vec::<String>::new());
}

#[test]
fn takes_a_standard_type_with_its_context_in_front_when_its_context_imports_something_else_from_there(
) {
    let source = "module shop\n\
         import { Time } from std.time\n\
         fn f(day: Option<std.time.Date>, at: Time): Int { 0 }\n\
     ";

    assert_eq!(errors(source), Vec::<String>::new());
}

#[test]
fn takes_a_standard_type_with_its_context_in_front_when_another_context_imports_it() {
    let clock = "module clock\n\
         import { Date } from std.time\n\
         fn f(day: Date): Int { 0 }\n\
     ";

    let shop = "module shop\nfn f(day: std.time.Date): Int { 0 }\n";

    assert_eq!(
        check_files(&[clock, shop]).err().unwrap_or_default(),
        Vec::<String>::new()
    );
}

#[test]
fn takes_a_standard_error_variant_and_function_with_their_context_in_front() {
    let source = "module shop\n\
         fn f(from: std.time.Date, to: std.time.Date): Int {\n\
             let failure: std.files.FileError = std.files.FileError.NotFound\n\
             let day = std.time.Date { year: 2024, month: 2, day: 28 }\n\
             std.time.days_between(from, std.time.add_days(day, 1))\n\
         }\n\
     ";

    assert_eq!(errors(source), Vec::<String>::new());
}

#[test]
fn still_names_the_import_a_plain_standard_name_needs() {
    let source = "module shop\n\
         fn f(day: std.time.Date): Date { day }\n\
     ";

    assert_error(source, "`Date` needs `import { Date } from std.time`");
}

#[test]
fn names_the_types_a_standard_context_written_in_croft_has() {
    assert_error(
        "module shop\nfn f(day: std.time.Datee): Int { 0 }\n",
        "`std.time` has no type `Datee`; it has `Date` and `Time`",
    );

    assert_error(
        "module shop\nfn f(): Int { std.time.days_betwen(std.time.Date { year: 1, month: 1, day: 1 }, std.time.Date { year: 1, month: 1, day: 1 }) }\n",
        "can't find `std.time.days_betwen` here",
    );

    assert_error(
        "module shop\nfn f(): std.files.FileError { std.files.FileError.NotFond }\n",
        "`std.files.FileError` has no variant `NotFond`",
    );
}

#[test]
fn takes_a_standard_type_written_in_croft_with_its_context_in_front_once_imported() {
    let source = "module shop\n\
         import { Date as Day, Time } from std.time\n\
         fn f(day: Option<std.time.Date>, at: Time): Int { 0 }\n\
         fn g(day: Day): std.time.Date { day }\n\
     ";

    assert_eq!(errors(source), Vec::<String>::new());
}

#[test]
fn takes_a_standard_type_the_caller_imported_as_a_type_argument() {
    let maths = "module maths\n\
         @export\n\
         fn twin<T>(item: T): T { item }\n\
         @export\nstruct Box<T> { item: T, count: Int }\n\
     ";

    let main = "module program\nimport { twin, Box } from maths\nimport { print } from std.console\n@io\nfn run(): Unit {\n\
         let day = std.time.Date { year: 2020, month: 1, day: 1 }\n\
         let boxed: Box<Option<std.time.Date>> = twin(Box { item: Some(day), count: 2 })\n\
         print(boxed.count.to_string())\n\
     } \n";

    assert_eq!(
        check_files(&[maths, main]).err().unwrap_or_default(),
        Vec::<String>::new()
    );
}
