//! Types that hold themselves, directly or through other types: each
//! value is kept whole inside the one holding it, so a type like that has
//! no size.

use super::{assert_error, dungeon, errors};

#[test]
fn reports_a_value_that_holds_itself() {
    assert_error(
        &dungeon("struct Node { next: Option<Node> }"),
        "struct `Node` holds itself, so it has no known size, and every type needs one; \
         hold an index into a list instead of `Node`, such as `next: Option<Int>`",
    );
}

#[test]
fn reports_a_value_that_holds_itself_in_a_list() {
    assert_error(
        &dungeon("struct Node { children: List<Node> & Length(0, 16) }"),
        "struct `Node` holds itself, so it has no known size, and every type needs one; \
         hold an index into a list instead of `Node`, such as `children: List<Int>`",
    );
}

#[test]
fn reports_a_value_whose_field_is_itself() {
    assert_error(
        &dungeon("struct Node { size: Int, next: Node }"),
        "struct `Node` holds itself, so it has no known size, and every type needs one; \
         hold an index into a list instead of `Node`, such as `next: Int`",
    );
}

#[test]
fn reports_a_value_that_holds_itself_in_a_map() {
    assert_error(
        &dungeon("struct Node { children: std.collections.Map<String & Length(0, 32), Node> & Length(0, 16) }"),
        "struct `Node` holds itself, so it has no known size, and every type needs one; \
         hold an index into a list instead of `Node`, such as \
         `children: std.collections.Map<String, Int>`",
    );
}

#[test]
fn reports_a_value_that_holds_itself_in_a_result() {
    assert_error(
        &dungeon("error Lost\nstruct Node { found: Result<Node, Lost> }"),
        "struct `Node` holds itself, so it has no known size, and every type needs one; \
         hold an index into a list instead of `Node`, such as `found: Result<Int, Lost>`",
    );
}

#[test]
fn reports_a_single_value_type_that_holds_itself() {
    assert_error(
        &dungeon("struct Id: Id"),
        "struct `Id` holds itself, so it has no known size, and every type needs one; \
         hold an index into a list instead of `Id`, such as `struct Id: Int`",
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
fn reports_types_that_hold_each_other_once() {
    assert_error(
        &dungeon("struct Ward { beds: List<Bed> & Length(0, 16) }\nstruct Bed { ward: Ward }"),
        "struct `Ward` goes round in a circle: `Ward` holds `Bed`, which holds `Ward`, \
         so they have no known size, and every type needs one; \
         hold an index into a list instead of one of them, such as `beds: List<Int>`",
    );

    assert_error(
        &dungeon("struct A: B\nstruct B: A"),
        "struct `A` goes round in a circle: `A` holds `B`, which holds `A`, \
         so they have no known size, and every type needs one; \
         hold an index into a list instead of one of them, such as `struct A: Int`",
    );
}

#[test]
fn reports_values_whose_fields_are_each_other() {
    assert_error(
        &dungeon("struct Pair { other: Link }\nstruct Link { back: Pair }"),
        "struct `Pair` goes round in a circle: `Pair` holds `Link`, which holds `Pair`, \
         so they have no known size, and every type needs one; \
         hold an index into a list instead of one of them, such as `other: Int`",
    );
}

#[test]
fn reports_a_circle_through_several_values_once() {
    assert_error(
        &dungeon(
            "struct A { b: B }\nstruct B { c: Option<C> }\nstruct C { a: List<A> & Length(0, 16) }",
        ),
        "struct `A` goes round in a circle: `A` holds `B`, which holds `C`, \
         which holds `A`, so they have no known size, and every type needs one; \
         hold an index into a list instead of one of them, such as `b: Int`",
    );
}

#[test]
fn reports_a_circle_through_an_error_at_the_error() {
    assert_error(
        &dungeon("struct Node { problem: Option<Lost> }\nerror Lost { at: Node }\nerror Uses {\n ..Lost\n }"),
        "error `Lost` can only hold another error directly, but its field `at` keeps \
         `Lost` inside `Node`; give `Lost` a field of type `Lost` instead",
    );
}

#[test]
fn reports_a_circle_through_an_enum() {
    assert_error(
        &dungeon(
            "enum Shape {\n  Dot\n  Group(parts: Parts)\n}\nstruct Parts { all: List<Shape> & Length(0, 16) }",
        ),
        "enum `Shape` goes round in a circle: `Shape` holds `Parts`, which holds `Shape`, \
         so they have no known size, and every type needs one; \
         hold an index into a list instead of one of them, such as `parts: Int`",
    );
}

#[test]
fn reports_enums_that_include_each_other() {
    assert_error(
        &dungeon("enum Move {\n  ..Turn\n  Stay\n}\nenum Turn {\n  ..Move\n  Left\n}"),
        "enum `Move` goes round in a circle: `Move` holds `Turn`, which holds `Move`, \
         so they have no known size, and every type needs one; \
         hold an index into a list instead of one of them",
    );

    assert_error(
        &dungeon("enum Move {\n  ..Move\n  Stay\n}"),
        "enum `Move` holds itself, so it has no known size, and every type needs one; \
         hold an index into a list instead of `Move`",
    );
}

#[test]
fn reports_enums_of_errors_that_include_each_other() {
    let source = dungeon(
        "error Locked\n\
         error DoorError {\n  ..Locked\n  ..GateError\n}\n\
         error GateError {\n  ..DoorError\n}",
    );

    assert_error(
        &source,
        "error `DoorError` goes round in a circle: `DoorError` holds `GateError`, \
         which holds `DoorError`, so they have no known size, and every type needs one; \
         hold an index into a list instead of one of them",
    );
}

#[test]
fn reports_a_circle_through_a_generic_value_at_the_type_using_it() {
    let source =
        dungeon("struct Pair<T> { first: T, second: T }\nstruct Node { links: Pair<Node> }");

    assert_error(
        &source,
        "struct `Node` goes round in a circle: `Node` holds `Pair<Node>`, which holds `Node`, \
         so they have no known size, and every type needs one; \
         hold an index into a list instead of one of them, such as `links: Int`",
    );
}

#[test]
fn reports_only_the_circle_and_not_what_holds_it() {
    assert_error(
        &dungeon("struct Outer { inner: Node }\nstruct Node { next: Option<Node> }"),
        "struct `Node` holds itself, so it has no known size, and every type needs one; \
         hold an index into a list instead of `Node`, such as `next: Option<Int>`",
    );
}

#[test]
fn reports_a_generic_value_that_holds_itself() {
    let source = dungeon(
        "struct Box<T> { item: T, next: Option<Box<T>> }\n\
         fn first(box: Box<Int>): Int { box.item }",
    );

    assert_error(
        &source,
        "struct `Box<Int>` holds itself, so it has no known size, and every type needs one; \
         hold an index into a list instead of `Box<Int>`, such as `next: Option<Int>`",
    );
}

#[test]
fn reports_a_circle_across_contexts() {
    let source = "module wards\n\
                    @export\nstruct Ward { beds: List<beds.Bed> & Length(0, 16) }\n\
                  \n\
                  module beds\n\
                    @export\nstruct Bed { ward: Option<wards.Ward> }\n\
                  ";

    assert_error(
        source,
        "struct `Ward` goes round in a circle: `Ward` holds `beds.Bed`, which holds `Ward`, \
         so they have no known size, and every type needs one; \
         hold an index into a list instead of one of them, such as `beds: List<Int>`",
    );
}

#[test]
fn accepts_a_type_that_holds_ids_of_its_own_kind() {
    let source = dungeon("struct Room { id: RoomId, exits: List<RoomId> & Length(0, 16) }");

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn accepts_enums_that_include_the_same_enum() {
    let source = dungeon(
        "enum Turn {\n  Left\n  Right\n}\n\
         enum Move {\n  ..Turn\n  Stay\n}\n\
         enum Step {\n  ..Move\n  ..Turn\n}",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn accepts_a_type_held_twice_by_another() {
    let source = dungeon(
        "struct Line { from: Position, to: Position }\n\
         struct Path { lines: List<Line> & Length(0, 16), start: Position }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}
