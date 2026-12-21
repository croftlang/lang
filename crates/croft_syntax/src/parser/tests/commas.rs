//! Parser tests for the optional comma after each member in braces.

use super::{only_context, parse_error, parse_ok};
use crate::ast::ContextItem;

#[test]
fn reads_a_comma_after_each_member_of_an_adapter() {
    let source = "module shop\nadapter ListFeed for Feed {\nleft: Int = 3,\n\
                  fn next() = left,\nfn done() = true,\n}\n";
    let file = parse_ok(source);

    let [ContextItem::Adapter(adapter)] = &only_context(&file).items[..] else {
        panic!("expected one adapter");
    };

    assert_eq!(adapter.fields.len(), 1);
    assert_eq!(adapter.operations.len(), 2);
}

#[test]
fn reads_a_comma_after_an_invariant_and_after_a_constraint() {
    let source = "module shop\nvalue Spot {\nx: Int where Range(0, 9),\ninvariant Inside,\n\
                  y: Int where Range(0, 9), Even,\n}\n";
    let file = parse_ok(source);

    let [ContextItem::Value(spot)] = &only_context(&file).items[..] else {
        panic!("expected one value");
    };

    assert_eq!(spot.fields.len(), 2);
    assert_eq!(spot.invariants.len(), 1);
    assert_eq!(spot.fields[1].constraints.len(), 2);
}

#[test]
fn still_reads_a_constraint_on_the_line_after_a_comma() {
    let file = parse_ok("module shop\nvalue Spot {\nx: Int where Range(0, 9),\n  Even\n}\n");

    let [ContextItem::Value(spot)] = &only_context(&file).items[..] else {
        panic!("expected one value");
    };

    assert_eq!(spot.fields[0].constraints.len(), 2);
}

#[test]
fn reads_a_comma_after_each_member_of_an_enum_and_port() {
    let source = "module shop\nenum Fault {\ninclude Shelf.Error,\nJammed(turns: Int),\n}\n\
                  port Feed {\nfn next(): Int,\nfn done(): Bool,\n}\n";
    let file = parse_ok(source);
    let items = &only_context(&file).items;

    let ContextItem::Enum(fault) = &items[0] else {
        panic!("expected an enum");
    };

    assert_eq!(fault.includes.len(), 1);
    assert_eq!(fault.variants.len(), 1);

    let ContextItem::Port(feed) = &items[1] else {
        panic!("expected a port");
    };

    assert_eq!(feed.operations.len(), 2);
}

#[test]
fn reads_a_comma_after_each_member_of_a_service_and_a_contract() {
    let source = "module shop\nservice Selling {\ncalls { Shelves },\n\
                  fn sell(from: Int, to: Int) {\nfrom != to,\nto where Range(0, 9),\n\
                  from where Range(0, 9),\ncalls { Feed },\n} = Unit,\nfn count() = 1,\n}\n";
    let file = parse_ok(source);

    let [ContextItem::Service(selling)] = &only_context(&file).items[..] else {
        panic!("expected one service");
    };

    assert_eq!(selling.calls.len(), 1);
    assert_eq!(selling.operations.len(), 2);

    let sell = &selling.operations[0];
    let parameters = sell.parameters.as_ref().expect("parameters");

    assert_eq!(sell.preconditions.len(), 1);
    assert_eq!(sell.calls.len(), 1);
    assert_eq!(parameters[0].constraints.len(), 1);
    assert_eq!(parameters[1].constraints.len(), 1);
}

#[test]
fn reads_a_comma_after_each_declaration_of_a_context() {
    let file = parse_ok("module shop\nconst MOST: Int = 9,\nvalue Spot { x: Int },\n");
    assert_eq!(only_context(&file).items.len(), 2);

    let file = parse_ok("module shop\n\nconst MOST: Int = 9,\nvalue Spot { x: Int },\n");
    assert_eq!(only_context(&file).items.len(), 2);
}

#[test]
fn needs_a_comma_between_fields_on_the_same_line() {
    assert_eq!(
        parse_error("module race\nvalue Speed { x: Int  y: Int }\n"),
        "fields on the same line are separated by commas: `value Speed { x: Int, y: Int }`"
    );
    assert_eq!(
        parse_error("module race\nerror Blocked { reason: String  at: Int }\n"),
        "fields on the same line are separated by commas: `error Blocked { reason: String, at: Int }`"
    );
}

#[test]
fn needs_a_comma_between_variant_fields_and_patterns_on_the_same_line() {
    assert_eq!(
        parse_error("module loot\nenum Item { Coins(count: Int  extra: Int) }\n"),
        "fields on the same line are separated by commas: `enum Item { Coins(count: Int, extra: Int) }`"
    );
    assert_eq!(
        parse_error("module loot\nenum Item { Coins  Flask }\n"),
        "variants on the same line are separated by commas: `enum Item { Coins, Flask }`"
    );
    assert_eq!(
        parse_error("module loot\nfn worth(item: Item): Int = match item {\n  Coins(count extra) -> count\n}\n"),
        "patterns on the same line are separated by commas: `Coins(count, extra) -> count`"
    );
}

#[test]
fn needs_a_comma_between_other_items_on_the_same_line() {
    assert_eq!(
        parse_error("module loot\nfn worth(item: Item): Int = match item { Coins -> 1  Flask -> 2 }\n"),
        "arms on the same line are separated by commas: `fn worth(item: Item): Int = match item { Coins -> 1, Flask -> 2 }`"
    );
    assert_eq!(
        parse_error("module loot\nimport { Item  Coins } from Bank\n"),
        "names on the same line are separated by commas: `import { Item, Coins } from Bank`"
    );
    assert_eq!(
        parse_error("module loot\nfn spot(): Spot = Spot { x: 1  y: 2 }\n"),
        "fields on the same line are separated by commas: `fn spot(): Spot = Spot { x: 1, y: 2 }`"
    );
}

#[test]
fn adds_the_missing_commas() {
    let source = "module race\nvalue Speed { x: Int  y: Int   z: Int }\nenum Gear { Low  High }\n";
    let expected = "module race\nvalue Speed { x: Int, y: Int, z: Int }\nenum Gear { Low, High }\n";

    assert_eq!(crate::add_missing_commas(source), expected);
}

#[test]
fn reads_a_comma_after_each_member_of_an_adapter_header() {
    let file =
        parse_ok("module shop\nadapter ListFeed for Feed\n\nleft: Int = 3,\nfn next() = left,\n");

    let [ContextItem::Adapter(adapter)] = &only_context(&file).items[..] else {
        panic!("expected one adapter");
    };

    assert_eq!(adapter.fields.len(), 1);
    assert_eq!(adapter.operations.len(), 1);
}
