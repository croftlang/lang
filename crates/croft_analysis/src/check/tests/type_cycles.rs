//! Types that hold themselves, directly or through other types: each
//! value is kept whole inside the one holding it, so a type like that has
//! no size.

use super::{assert_error, dungeon, errors};

#[test]
fn reports_a_value_that_holds_itself() {
    assert_error(
        &dungeon("value Node { next: Option<Node> }"),
        "value `Node` holds itself, so it has no known size, and every type needs one; \
         hold an index into a list instead of `Node`, such as `next: Option<Int>`",
    );
}

#[test]
fn reports_a_value_that_holds_itself_in_a_list() {
    assert_error(
        &dungeon("value Node { children: List<Node> }"),
        "value `Node` holds itself, so it has no known size, and every type needs one; \
         hold an index into a list instead of `Node`, such as `children: List<Int>`",
    );
}

#[test]
fn reports_a_value_whose_field_is_itself() {
    assert_error(
        &dungeon("value Node { size: Int, next: Node }"),
        "value `Node` holds itself, so it has no known size, and every type needs one; \
         hold an index into a list instead of `Node`, such as `next: Int`",
    );
}

#[test]
fn reports_a_value_that_holds_itself_in_a_map() {
    assert_error(
        &dungeon("value Node { children: Std.Collections.Map<String, Node> }"),
        "value `Node` holds itself, so it has no known size, and every type needs one; \
         hold an index into a list instead of `Node`, such as \
         `children: Std.Collections.Map<String, Int>`",
    );
}

#[test]
fn reports_a_value_that_holds_itself_in_a_result() {
    assert_error(
        &dungeon("error Lost {}\nvalue Node { found: Result<Node, Lost> }"),
        "value `Node` holds itself, so it has no known size, and every type needs one; \
         hold an index into a list instead of `Node`, such as `found: Result<Int, Lost>`",
    );
}

#[test]
fn reports_a_single_value_type_that_holds_itself() {
    assert_error(
        &dungeon("value Id: Id"),
        "value `Id` holds itself, so it has no known size, and every type needs one; \
         hold an index into a list instead of `Id`, such as `value Id: Int`",
    );
}

#[test]
fn reports_an_enum_that_holds_itself() {
    assert_error(
        &dungeon("enum Tree {\n  Leaf\n  Branch(left: Tree, right: Tree)\n}"),
        "enum `Tree` holds itself, so it has no known size, and every type needs one; \
         hold an index into a list instead of `Tree`, such as `left: Int`",
    );
}

#[test]
fn reports_an_aggregate_that_holds_itself() {
    assert_error(
        &dungeon("aggregate Room { id: RoomId, next: Option<Room> }"),
        "aggregate `Room` holds itself, so it has no known size, and every type needs one; \
         hold an id instead of `Room`, such as a list of ids",
    );
}

#[test]
fn reports_types_that_hold_each_other_once() {
    assert_error(
        &dungeon("value Ward { beds: List<Bed> }\nvalue Bed { ward: Ward }"),
        "value `Ward` goes round in a circle: `Ward` holds `Bed`, which holds `Ward`, \
         so they have no known size, and every type needs one; \
         hold an index into a list instead of one of them, such as `beds: List<Int>`",
    );

    assert_error(
        &dungeon("value A: B\nvalue B: A"),
        "value `A` goes round in a circle: `A` holds `B`, which holds `A`, \
         so they have no known size, and every type needs one; \
         hold an index into a list instead of one of them, such as `value A: Int`",
    );
}

#[test]
fn reports_values_whose_fields_are_each_other() {
    assert_error(
        &dungeon("value Pair { other: Link }\nvalue Link { back: Pair }"),
        "value `Pair` goes round in a circle: `Pair` holds `Link`, which holds `Pair`, \
         so they have no known size, and every type needs one; \
         hold an index into a list instead of one of them, such as `other: Int`",
    );
}

#[test]
fn reports_a_circle_through_several_values_once() {
    assert_error(
        &dungeon("value A { b: B }\nvalue B { c: Option<C> }\nvalue C { a: List<A> }"),
        "value `A` goes round in a circle: `A` holds `B`, which holds `C`, \
         which holds `A`, so they have no known size, and every type needs one; \
         hold an index into a list instead of one of them, such as `b: Int`",
    );
}

#[test]
fn reports_a_circle_through_an_error_at_the_error() {
    assert_error(
        &dungeon("value Node { problem: Option<Lost> }\nerror Lost { at: Node }"),
        "error `Lost` can only hold another error directly, but its field `at` keeps \
         `Lost` inside `Node`; give `Lost` a field of type `Lost` instead",
    );
}

#[test]
fn reports_a_circle_through_an_enum() {
    assert_error(
        &dungeon("enum Shape {\n  Dot\n  Group(parts: Parts)\n}\nvalue Parts { all: List<Shape> }"),
        "enum `Shape` goes round in a circle: `Shape` holds `Parts`, which holds `Shape`, \
         so they have no known size, and every type needs one; \
         hold an index into a list instead of one of them, such as `parts: Int`",
    );
}

#[test]
fn reports_enums_that_include_each_other() {
    assert_error(
        &dungeon("enum Move {\n  include Turn\n  Stay\n}\nenum Turn {\n  include Move\n  Left\n}"),
        "enum `Move` goes round in a circle: `Move` holds `Turn`, which holds `Move`, \
         so they have no known size, and every type needs one; \
         hold an index into a list instead of one of them",
    );

    assert_error(
        &dungeon("enum Move {\n  include Move\n  Stay\n}"),
        "enum `Move` holds itself, so it has no known size, and every type needs one; \
         hold an index into a list instead of `Move`",
    );
}

#[test]
fn reports_enums_of_errors_that_include_each_other() {
    let source = dungeon(
        "error Locked {}\n\
         enum DoorError {\n  include Locked\n  include GateError\n}\n\
         enum GateError {\n  include DoorError\n}",
    );

    assert_error(
        &source,
        "enum `DoorError` goes round in a circle: `DoorError` holds `GateError`, \
         which holds `DoorError`, so they have no known size, and every type needs one; \
         hold an index into a list instead of one of them",
    );
}

#[test]
fn reports_a_circle_through_a_generic_value_at_the_type_using_it() {
    let source = dungeon("value Pair<T> { first: T, second: T }\nvalue Node { links: Pair<Node> }");

    assert_error(
        &source,
        "value `Node` goes round in a circle: `Node` holds `Pair<Node>`, which holds `Node`, \
         so they have no known size, and every type needs one; \
         hold an index into a list instead of one of them, such as `links: Int`",
    );
}

#[test]
fn reports_only_the_circle_and_not_what_holds_it() {
    assert_error(
        &dungeon("value Outer { inner: Node }\nvalue Node { next: Option<Node> }"),
        "value `Node` holds itself, so it has no known size, and every type needs one; \
         hold an index into a list instead of `Node`, such as `next: Option<Int>`",
    );
}

#[test]
fn reports_a_generic_value_that_holds_itself() {
    let source = dungeon(
        "value Box<T> { item: T, next: Option<Box<T>> }\n\
         fn first(box: Box<Int>): Int = box.item",
    );

    assert_error(
        &source,
        "value `Box<Int>` holds itself, so it has no known size, and every type needs one; \
         hold an index into a list instead of `Box<Int>`, such as `next: Option<Int>`",
    );
}

#[test]
fn reports_a_circle_across_contexts() {
    let source = "context Wards {\n\
                    export { Ward }\n\
                    import { Bed } from Beds\n\
                    value Ward { beds: List<Bed> }\n\
                  }\n\
                  context Beds {\n\
                    export { Bed }\n\
                    import { Ward } from Wards\n\
                    value Bed { ward: Option<Ward> }\n\
                  }";

    assert_error(
        source,
        "value `Ward` goes round in a circle: `Ward` holds `Beds.Bed`, which holds `Ward`, \
         so they have no known size, and every type needs one; \
         hold an index into a list instead of one of them, such as `beds: List<Int>`",
    );
}

#[test]
fn reports_an_entity_that_holds_itself() {
    let source = "context Dungeon {\n\
                    identity RoomId for Room: Int\n\
                    identity EnemyId for Enemy: Int\n\
                    aggregate Room {\n\
                      id: RoomId\n\
                      entity Enemy {\n\
                        id: EnemyId\n\
                        leader: Option<Enemy>\n\
                      }\n\
                    }\n\
                  }";

    assert_error(
        source,
        "entity `Room.Enemy` holds itself, so it has no known size, and every type needs one; \
         hold an id instead of `Room.Enemy`, such as a list of ids",
    );
}

#[test]
fn tells_a_circle_through_an_aggregate_to_hold_an_id() {
    assert_error(
        &dungeon("aggregate Room { id: RoomId, doors: List<Door> }\nvalue Door { to: Room }"),
        "aggregate `Room` goes round in a circle: `Room` holds `Door`, which holds `Room`, \
         so they have no known size, and every type needs one; \
         hold an id instead of one of them, such as a list of ids",
    );
}

#[test]
fn accepts_a_type_that_holds_ids_of_its_own_kind() {
    let source = dungeon("aggregate Room { id: RoomId, exits: List<RoomId> }");

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn accepts_enums_that_include_the_same_enum() {
    let source = dungeon(
        "enum Turn {\n  Left\n  Right\n}\n\
         enum Move {\n  include Turn\n  Stay\n}\n\
         enum Step {\n  include Move\n  include Turn\n}",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn accepts_a_type_held_twice_by_another() {
    let source = dungeon(
        "value Line { from: Position, to: Position }\n\
         value Path { lines: List<Line>, start: Position }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}
