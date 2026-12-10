//! What an aggregate a repository saves can hold: never a `Float`, which a
//! save can't keep exactly, and never a `Result`, which a save has no way to
//! write, in its own fields or anywhere inside them.

use super::{assert_error, dungeon, errors};

/// The message for a `Float` in `Room`'s field `field`, held as `inside`
/// says when it isn't the field itself.
fn float_in(field: &str, inside: &str) -> String {
    format!(
        "repository `Rooms` saves `Room`, so its field `{field}` can't hold a `Float`{inside}; \
         use a `Decimal` instead, such as `Decimal<2>`"
    )
}

/// The message for a `Result` in `Room`'s field `field`, held as `inside`
/// says when it isn't the field itself.
fn result_in(field: &str, inside: &str) -> String {
    format!(
        "repository `Rooms` saves `Room`, so its field `{field}` can't hold a `Result`{inside}; \
         keep the value in an `Option` or the error in a field of its own instead"
    )
}

/// A context whose `Room` has the fields `fields` and is saved by `Rooms`,
/// with `extra` beside it.
fn saved(fields: &str, extra: &str) -> String {
    dungeon(&format!(
        "aggregate Room {{\n id: RoomId\n {fields}\n }}\nrepository Rooms for Room\nerror Broke\n{extra}"
    ))
}

#[test]
fn says_a_saved_aggregate_cant_hold_a_float() {
    assert_error(&saved("weight: Float", ""), &float_in("weight", ""));
}

#[test]
fn says_a_saved_aggregate_cant_hold_a_result() {
    assert_error(
        &saved("outcome: Result<Int, Broke>", ""),
        &result_in("outcome", ""),
    );
}

#[test]
fn looks_inside_collections_and_options() {
    assert_eq!(
        errors(&saved(
            "weights: List<Option<Float>>\n prices: Std.Collections.Map<String, Float>\n tries: Option<Result<Int, Broke>>",
            "",
        )),
        vec![
            float_in("weights", ""),
            float_in("prices", ""),
            result_in("tries", ""),
        ],
    );
}

#[test]
fn looks_inside_values_enums_errors_and_entities() {
    let extra = "value Spot { x: Int, y: Float }\n\
                 enum Shape {\n Dot\n Circle(radius: Float)\n }\n\
                 error Torn { by: Float }\n\
                 value Tries { last: Result<Int, Broke> }";

    assert_eq!(
        errors(&saved(
            "spot: Spot\n shape: Shape\n torn: Option<Torn>\n tries: List<Tries>",
            extra,
        )),
        vec![
            float_in("spot", ", as `Spot.y` does"),
            float_in("shape", ", as `Shape.Circle.radius` does"),
            float_in("torn", ", as `Torn.by` does"),
            result_in("tries", ", as `Tries.last` does"),
        ],
    );

    let entity = dungeon(
        "aggregate Room {\n id: RoomId\n chairs: List<Chair>\n \
         entity Chair { id: ChairId, height: Float }\n }\n\
         identity ChairId for Room.Chair: Int\n\
         repository Rooms for Room",
    );

    assert_error(
        &entity,
        &float_in("chairs", ", as `Room.Chair.height` does"),
    );
}

#[test]
fn looks_inside_generic_values() {
    let source = saved(
        "pair: Pair<Int, Float>\n plain: Pair<Int, Int>",
        "value Pair<A, B> { first: A, second: B }",
    );

    assert_error(
        &source,
        &float_in("pair", ", as `Pair<Int, Float>.second` does"),
    );
}

#[test]
fn leaves_unsaved_floats_and_results_alone() {
    let source = dungeon(
        "aggregate Room {\n id: RoomId\n weight: Float\n outcome: Result<Int, Broke>\n }\n\
         error Broke\n\
         value Spot { x: Float, last: Result<Int, Broke> }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());

    let decimal = saved(
        "price: Std.Numbers.Decimal<2>\n spot: Spot",
        "value Spot { x: Int }",
    );

    assert_eq!(errors(&decimal), Vec::<String>::new());
}

#[test]
fn follows_a_value_that_holds_itself_once() {
    let source = saved(
        "tree: Tree",
        "value Tree { leaves: List<Tree>, weight: Float }",
    );

    // The circle is its own error; this one is only that following it ends.
    assert_eq!(
        errors(&source),
        vec![
            float_in("tree", ", as `Tree.weight` does"),
            "value `Tree` holds itself, so it has no known size, and every type needs one; \
             hold an index into a list instead of `Tree`, such as `leaves: List<Int>`"
                .to_string(),
        ]
    );
}
