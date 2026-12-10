//! Parser tests for the optional comma after each member in braces.

use super::{only_context, parse_error, parse_ok};
use crate::ast::ContextItem;

#[test]
fn reads_a_comma_after_each_member_of_an_aggregate() {
    let source = "context Shop {\n aggregate Shelf {\n id: ShelfId,\n stock: Int where Range(0, 99),\n \
                  invariant Stocked,\n entity Slot { at: Int },\n error Empty,\n event Sold { count: Int },\n \
                  command Sell(count: Int) = Unit,\n factory Open(id: ShelfId) = Unit,\n }\n}";
    let file = parse_ok(source);

    let [ContextItem::Aggregate(shelf)] = &only_context(&file).items[..] else {
        panic!("expected one aggregate");
    };

    assert_eq!(shelf.fields.len(), 2);
    assert_eq!(shelf.invariants.len(), 1);
    assert_eq!(shelf.entities.len(), 1);
    assert_eq!(shelf.errors.len(), 1);
    assert_eq!(shelf.events.len(), 1);
    assert_eq!(shelf.commands.len(), 1);
    assert_eq!(shelf.factories.len(), 1);
}

#[test]
fn reads_a_comma_after_each_member_of_an_aggregate_header() {
    let file = parse_ok("context Shop\naggregate Shelf\n\nid: ShelfId,\nerror Empty,\n");

    let [ContextItem::Aggregate(shelf)] = &only_context(&file).items[..] else {
        panic!("expected one aggregate");
    };

    assert_eq!(shelf.fields.len(), 1);
    assert_eq!(shelf.errors.len(), 1);
}

#[test]
fn reads_a_comma_after_each_member_of_an_adapter() {
    let source = "context Shop {\n adapter ListFeed for Feed {\n left: Int = 3,\n \
                  fn next() = left,\n fn done() = true,\n }\n}";
    let file = parse_ok(source);

    let [ContextItem::Adapter(adapter)] = &only_context(&file).items[..] else {
        panic!("expected one adapter");
    };

    assert_eq!(adapter.fields.len(), 1);
    assert_eq!(adapter.operations.len(), 2);
}

#[test]
fn reads_a_comma_after_an_invariant_and_after_a_constraint() {
    let source = "context Shop {\n value Spot {\n x: Int where Range(0, 9),\n invariant Inside,\n \
                  y: Int where Range(0, 9), Even,\n }\n}";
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
    let file =
        parse_ok("context Shop {\n value Spot {\n x: Int where Range(0, 9),\n   Even\n }\n}");

    let [ContextItem::Value(spot)] = &only_context(&file).items[..] else {
        panic!("expected one value");
    };

    assert_eq!(spot.fields[0].constraints.len(), 2);
}

#[test]
fn reads_a_comma_after_each_member_of_an_enum_port_and_repository() {
    let source =
        "context Shop {\n enum Fault {\n include Shelf.Error,\n Jammed(turns: Int),\n }\n \
                  port Feed {\n fn next(): Int,\n fn done(): Bool,\n }\n \
                  repository Shelves for Shelf {\n fn all(): List<Shelf>,\n }\n}";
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

    let ContextItem::Repository(shelves) = &items[2] else {
        panic!("expected a repository");
    };

    assert_eq!(shelves.operations.as_ref().map(Vec::len), Some(1));
}

#[test]
fn reads_a_comma_after_each_member_of_a_service_and_a_contract() {
    let source = "context Shop {\n service Selling {\n calls { Shelves },\n \
                  fn sell(from: Int, to: Int) {\n from != to,\n to where Range(0, 9),\n \
                  from where Range(0, 9),\n calls { Feed },\n } = Unit,\n fn count() = 1,\n }\n}";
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
    let file = parse_ok("context Shop {\n const MOST: Int = 9,\n value Spot { x: Int },\n}");
    assert_eq!(only_context(&file).items.len(), 2);

    let file = parse_ok("context Shop\n\nconst MOST: Int = 9,\nvalue Spot { x: Int },\n");
    assert_eq!(only_context(&file).items.len(), 2);
}

#[test]
fn reads_a_comma_after_each_member_of_the_domain() {
    let source = "domain Store {\n contexts { Shop },\n import { Sell } from Shop,\n \
                  calls { Console },\n} = Unit";
    let file = parse_ok(source);
    let domain = &file.domains[0];

    assert_eq!(domain.contexts.len(), 1);
    assert_eq!(domain.imports.len(), 1);
    assert_eq!(domain.calls.len(), 1);
}

#[test]
fn needs_a_comma_between_fields_on_the_same_line() {
    assert_eq!(
        parse_error("context Race {\n  value Speed { x: Int  y: Int }\n}"),
        "fields on the same line are separated by commas: `value Speed { x: Int, y: Int }`"
    );
    assert_eq!(
        parse_error("context Race {\n  error Blocked { reason: String  at: Int }\n}"),
        "fields on the same line are separated by commas: `error Blocked { reason: String, at: Int }`"
    );
}

#[test]
fn needs_a_comma_between_variant_fields_and_patterns_on_the_same_line() {
    assert_eq!(
        parse_error("context Loot {\n  enum Item { Coins(count: Int  extra: Int) }\n}"),
        "fields on the same line are separated by commas: `enum Item { Coins(count: Int, extra: Int) }`"
    );
    assert_eq!(
        parse_error("context Loot {\n  enum Item { Coins  Flask }\n}"),
        "variants on the same line are separated by commas: `enum Item { Coins, Flask }`"
    );
    assert_eq!(
        parse_error("context Loot {\n  fn worth(item: Item): Int = match item {\n    Coins(count extra) -> count\n  }\n}"),
        "patterns on the same line are separated by commas: `Coins(count, extra) -> count`"
    );
}

#[test]
fn needs_a_comma_between_other_items_on_the_same_line() {
    assert_eq!(
        parse_error("context Loot {\n  fn worth(item: Item): Int = match item { Coins -> 1  Flask -> 2 }\n}"),
        "arms on the same line are separated by commas: `fn worth(item: Item): Int = match item { Coins -> 1, Flask -> 2 }`"
    );
    assert_eq!(
        parse_error("context Loot {\n  import { Item  Coins } from Bank\n}"),
        "names on the same line are separated by commas: `import { Item, Coins } from Bank`"
    );
    assert_eq!(
        parse_error("context Loot {\n  fn spot(): Spot = Spot { x: 1  y: 2 }\n}"),
        "fields on the same line are separated by commas: `fn spot(): Spot = Spot { x: 1, y: 2 }`"
    );
}

#[test]
fn adds_the_missing_commas() {
    let source =
        "context Race {\n  value Speed { x: Int  y: Int   z: Int }\n  enum Gear { Low  High }\n}\n";
    let expected =
        "context Race {\n  value Speed { x: Int, y: Int, z: Int }\n  enum Gear { Low, High }\n}\n";

    assert_eq!(crate::add_missing_commas(source), expected);
}

#[test]
fn reads_a_comma_after_each_member_of_an_adapter_header() {
    let file =
        parse_ok("context Shop\nadapter ListFeed for Feed\n\nleft: Int = 3,\nfn next() = left,\n");

    let [ContextItem::Adapter(adapter)] = &only_context(&file).items[..] else {
        panic!("expected one adapter");
    };

    assert_eq!(adapter.fields.len(), 1);
    assert_eq!(adapter.operations.len(), 1);
}
