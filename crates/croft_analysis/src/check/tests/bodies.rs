//! Type checking bodies: expressions, methods, literals, matches and generics.

use super::{assert_error, errors};

/// A small context with an aggregate, to write bodies against.
fn game(extra: &str) -> String {
    format!(
        "context Game {{\n\
         import {{ trim, starts_with }} from Std.Text\n\
         import {{ Decimal, max, min, abs }} from Std.Numbers\n\
         identity RoomId for Room: Int where Range(1, 20)\n\
         identity EnemyId for Enemy: Int where Range(0, 9)\n\
         enum Direction {{ North, South }}\n\
         value Position {{ x: Int, y: Int }}\n\
         aggregate Room {{\n\
             id: RoomId\n\
             lives: Int\n\
             entity Enemy {{\n id: EnemyId\n hit_points: Int\n }}\n\
             enemies: List<Enemy>\n\
             error NotFound\n\
             event Moved {{ to: Position }}\n\
             command Heal(amount: Int) = {{\n set lives = lives + amount\n }}\n\
         }}\n\
         {extra}\n}}"
    )
}

#[test]
fn accepts_the_small_game() {
    assert_eq!(errors(&game("")), Vec::<String>::new());
}

#[test]
fn checks_a_body_against_its_return_type() {
    assert_error(
        &game("fn f(): Int = \"three\""),
        "expected `Int`, found `String`",
    );

    assert_error(
        &game("fn f(): Int = 1 + true"),
        "expected `Int`, found `Bool`",
    );

    assert_error(&game("fn f(): Int = width"), "can't find `width` here");
}

#[test]
fn keeps_identities_apart() {
    assert_eq!(
        errors(&game("const FIRST: RoomId = 1")),
        Vec::<String>::new()
    );

    let source = game("fn f(enemy: EnemyId): RoomId = enemy");
    assert_error(&source, "expected `RoomId`, found `EnemyId`");
}

#[test]
fn finds_bare_variants_from_the_expected_type() {
    let source =
        game("fn f(up: Bool): Option<Direction> = {\n if up {\n Some(North)\n }\n Some(South)\n}");
    assert_eq!(errors(&source), Vec::<String>::new());

    let source = game("fn f(up: Bool): Direction = {\n if up {\n 3\n }\n South\n}");

    assert_error(
        &source,
        "this guard gives back `Int`, but the body gives back `Direction`",
    );
}

#[test]
fn checks_records_and_with() {
    assert_error(
        &game("fn f(): Position = Position { x: 1 }"),
        "`Position` needs a value for `y`",
    );

    let source = game("fn f(p: Position): Position = p with { z: 1 }");
    assert_error(&source, "`Position` has no field `z`");
}

#[test]
fn shows_how_to_make_a_type_named_where_a_value_belongs() {
    assert_error(
        &game("fn f(): Position = Position"),
        "`Position` is a type, not a value: make one with `Position { ... }`",
    );

    assert_error(
        &game("value Day: Int\nfn f(): Day = Day"),
        "`Day` is a type, not a value: make one with `Day(...)`",
    );

    let source = game("fn f(): List<Position> = [Position with { x: 1, y: 2 }]");

    assert_eq!(
        errors(&source),
        vec!["`with` copies a `Position` you already have; make a new one with `Position { ... }`"]
    );
}

#[test]
fn checks_every_variant_is_matched() {
    let source = game("fn f(d: Direction): Int = match d {\n North -> 1\n}");
    assert_error(&source, "this match doesn't handle `South`");

    let source = game("fn f(d: Option<Int>): Int = match d {\n Some(n) -> n\n None -> 0\n}");
    assert_eq!(errors(&source), Vec::<String>::new());

    let source = game("fn f(n: Float): Int = match n {\n _ -> 0\n}");
    assert_error(&source, "can't match on `Float`");
}

#[test]
fn checks_list_methods_and_lambdas() {
    let source = game("fn f(room: Room): List<EnemyId> = room.enemies.filter(e -> e.hit_points > 0).map(e -> e.id)");
    assert_eq!(errors(&source), Vec::<String>::new());

    let source = game("fn f(room: Room): Bool = room.enemies.all(e -> e.hit_points)");

    assert_error(
        &source,
        "the lambda passed to `all` must give back `Bool`, found `Int`",
    );

    let source = game("fn f(room: Room, id: RoomId): Bool = room.enemies.contains(id)");
    assert_error(&source, "expected `EnemyId`, found `RoomId`");

    // An entity is changed by its identity, with `replace`, never by place.
    let source = game("fn f(room: Room): Int = room.enemies.set(0, room).length()");
    assert_error(&source, "`List<Room.Enemy>` has no method `set`");
}

#[test]
fn checks_string_methods() {
    assert_eq!(
        errors(&game(
            "fn f(name: String): Bool = name.trim().starts_with(\"Sir\")"
        )),
        Vec::<String>::new()
    );

    assert_error(
        &game("fn f(name: String): Int = name.shout()"),
        "`String` has no method `shout`",
    );
}

#[test]
fn checks_bit_operators() {
    let source = game("fn f(bits: Int): Bool = bits & 0b100 != 0 && ~bits >> 1 > 0");
    assert_eq!(errors(&source), Vec::<String>::new());

    assert_error(
        &game("fn f(on: Bool): Int = on & 1"),
        "expected `Int`, found `Bool`",
    );

    assert_error(
        &game("fn f(bits: Int): Int = bits << 32"),
        "can't shift by 32, only by 0 to 31",
    );
}

#[test]
fn reads_arithmetic_on_decimal_literals_as_the_decimal_expected() {
    let source = game(
        "fn change(): Decimal<2> = 0.01 - 0.02\n\
         fn left(): Decimal<2> = 2 - 0.01\n\
         fn steps(): Decimal<2> = (1.5 - 0.25) * 2 + 0.01\n\
         fn owed(): Decimal<2> = {\n let owed: Decimal<2> = 0.10 - 0.25\n owed\n}",
    );
    assert_eq!(errors(&source), Vec::<String>::new());

    assert_error(
        &game("fn change(): Decimal<2> = 0.123 - 0.1"),
        "`0.123` has more than 2 decimal places",
    );

    assert_error(
        &game("fn change(): Decimal<2> = 21474836.47 + 0.01"),
        "`21474836.47 + 0.01` gives 21474836.48, which doesn't fit in 32 bits as a `Decimal<2>`",
    );
}

#[test]
fn checks_decimals() {
    let source = game(
        "fn f(price: Decimal<2>, count: Int): Decimal<2> = {\n let tax: Decimal<2> = 0.2\n price * count + price * tax - 1\n}",
    );

    assert_eq!(errors(&source), Vec::<String>::new());

    assert_error(
        &game("fn f(): Decimal<2> = 2.505"),
        "`2.505` has more than 2 decimal places",
    );

    assert_error(
        &game("fn f(price: Decimal): Int = 0"),
        "`Decimal` needs its decimal places, as in `Decimal<2>`",
    );

    assert_error(
        &game("fn f(price: Decimal<9>): Int = 0"),
        "`Decimal` has 1 to 6 decimal places, found 9",
    );

    assert_error(
        &game("fn f(a: Decimal<2>, b: Decimal<3>): Decimal<2> = a + b"),
        "expected `Decimal<2>`, found `Decimal<3>`",
    );

    assert_error(
        &game("fn f(a: Decimal<2>): Decimal<2> = a % 2"),
        "a `Decimal` has no remainder",
    );

    // Where a `Decimal` is expected, the `1` is one, so it can be divided.
    assert_eq!(
        errors(&game("fn f(a: Decimal<2>): Decimal<2> = 1 / a")),
        Vec::<String>::new()
    );

    assert_error(
        &game("fn f(a: Decimal<2>): Decimal<2> = {\n let r = 1 / a\n r\n}"),
        "only a `Decimal` can be divided by a `Decimal`",
    );

    assert_error(
        &game("fn f(counts: List<Int>): List<Decimal<2>> = counts"),
        "expected `List<Decimal<2>>`, found `List<Int>`",
    );
}

#[test]
fn checks_imports_from_standard_contexts() {
    assert_error(
        "context Shop {\n fn f(name: String): String = name.to_upper()\n}",
        "`to_upper` needs `import { to_upper } from Std.Text`",
    );

    assert_error(
        "context Shop {\n fn f(a: Int): Int = abs(a)\n}",
        "`abs` needs `import { abs } from Std.Numbers`",
    );

    assert_error(
        "context Shop {\n import { shout } from Std.Text\n}",
        "`Std.Text` doesn't provide `shout`",
    );

    let source = "context Shop {\n import { to_upper } from Std.Text\n fn f(names: List<String>): Bool = names.contains(\"A\") && names.length() > 0\n fn g(name: String): String = name.to_upper()\n}";
    assert_eq!(errors(source), Vec::<String>::new());
}

#[test]
fn checks_bytes() {
    let source = "context Shop {\n import { to_text } from Std.Text\n fn f(): Option<Int> = {\n let data: Bytes = [1, 2, 0xFF]\n data.add(3).get(0)\n }\n fn g(data: Bytes where Length(0, 512)): String = data.to_text()\n}";
    assert_eq!(errors(source), Vec::<String>::new());

    assert_error(
        "context Shop {\n fn f(): Bytes = [1, 256]\n}",
        "a byte is from 0 to 255, found 256",
    );

    assert_error(
        "context Shop {\n fn f(data: Bytes): String = data.to_text()\n}",
        "`to_text` needs `import { to_text } from Std.Text`",
    );

    // `+` joins `Bytes`, with a literal on either side.
    let source = "context Shop {\n fn f(data: Bytes): Bytes = [0] + data + [1, 2]\n}";
    assert_eq!(errors(source), Vec::<String>::new());

    assert_error(
        "context Shop {\n fn f(data: Bytes): Bytes = data + 1\n}",
        "expected `Bytes`, found `Int`",
    );

    assert_error(
        "context Shop {\n fn f(data: Bytes): Bytes = data - data\n}",
        "can't do arithmetic on `Bytes`",
    );
}

/// A byte known without running the program, in a literal or given to `add`
/// or `set`, must be from 0 to 255, and a number given to `add_u16` from 0 to
/// 65535: C would keep only its low bits.
#[test]
fn checks_known_bytes() {
    let shop = |body: &str| format!("context Shop {{\n const BIG: Int = 300\n {body}\n}}");

    let source =
        shop("fn f(data: Bytes): Bytes = [BIG - 45, 0] + data.add(255).set(0, 0).add_u16(65535)");
    assert_eq!(errors(&source), Vec::<String>::new());

    assert_error(
        &shop("fn f(): Bytes = [1, BIG]"),
        "a byte is from 0 to 255, found `BIG`, which is 300",
    );

    assert_error(
        &shop("fn f(): Bytes = [-1]"),
        "a byte is from 0 to 255, found -1",
    );

    assert_error(
        &shop("fn f(): Bytes = [250 + 6]"),
        "a byte is from 0 to 255, found `250 + 6`, which is 256",
    );

    assert_error(
        &shop("fn f(): Bytes = {\n let most = BIG\n [most]\n }"),
        "a byte is from 0 to 255, found `most`, which is 300",
    );

    assert_error(
        &shop("fn f(data: Bytes): Bytes = data.add(BIG)"),
        "a byte is from 0 to 255, found `BIG`, which is 300",
    );

    assert_error(
        &shop("fn f(data: Bytes): Bytes = data.set(0, 256)"),
        "a byte is from 0 to 255, found 256",
    );

    assert_error(
        &shop("fn f(data: Bytes): Bytes = data.add_u16_be(65536)"),
        "a number in two bytes is from 0 to 65535, found 65536",
    );
}

#[test]
fn handles_the_rest_of_a_match_with_a_wildcard() {
    let source = game("fn f(d: Direction): Int = match d {\n North -> 1\n _ -> 0\n}");
    assert_eq!(errors(&source), Vec::<String>::new());

    assert_error(
        &game("fn f(d: Direction): Int = match d {\n _ -> 0\n North -> 1\n}"),
        "`_` handles everything left, so it must be the last arm",
    );

    assert_error(
        &game("fn f(d: Direction): Int = match d {\n North -> 1\n South -> 2\n _ -> 0\n}"),
        "every variant is already handled, so `_` is never reached",
    );

    assert_error(
        &game("fn f(d: Option<Int>): Int = match d {\n Some(n) -> n\n _(x) -> 0\n}"),
        "`_` stands for several variants, so it can't name their fields",
    );
}

#[test]
fn checks_single_value_types() {
    let source = "context Shop {\n value Score: Int where Range(0, 999)\n fn f(score: Score): Score = Score(score.value + 1)\n fn g(): Score = 7\n}";
    assert_eq!(errors(source), Vec::<String>::new());

    assert_error(
        "context Shop {\n value Score: Int\n fn f(n: Int): Score = n\n}",
        "expected `Score`, found `Int`",
    );

    assert_error(
        "context Shop {\n value Score: Int\n fn f(score: Score): Score = score + 1\n}",
        "can't do arithmetic on `Score`",
    );

    assert_error(
        "context Shop {\n value Point { x: Int }\n fn f(): Point = Point(3)\n}",
        "`Point` is made with its fields: `Point { ... }`",
    );
}

#[test]
fn checks_maps() {
    let source = "context Shop {\n import { Map } from Std.Collections\n fn f(stock: Map<String, Int> where Length(0, 8)): Option<Int> = stock.set(\"key\", 1).get(\"key\")\n fn g(): Map<Int, Bool> = [:]\n fn h(): Int = [\"a\": 1].keys().length()\n}";
    assert_eq!(errors(source), Vec::<String>::new());

    assert_error(
        "context Shop {\n fn f(stock: Map<String, Int>): Int = 0\n}",
        "`Map` needs `import { Map } from Std.Collections`",
    );

    assert_error(
        "context Shop {\n import { Map } from Std.Collections\n fn f(): Map<String, Int> = [\"a\": true]\n}",
        "expected `Int`, found `Bool`",
    );

    assert_error(
        "context Shop {\n import { Map } from Std.Collections\n fn f(): Int = [:].length()\n}",
        "an empty map needs its type from where it goes, such as `let stock: Map<String, Int> = [:]`",
    );
}

#[test]
fn checks_generics_through_their_instances() {
    let source = "context Shop {\n value Pair<A, B> { first: A, second: B }\n fn swap<A, B>(pair: Pair<A, B>): Pair<B, A> = Pair { first: pair.second, second: pair.first }\n fn f(): Pair<String, Int> = swap(Pair { first: 1, second: \"a\" })\n}";
    assert_eq!(errors(source), Vec::<String>::new());

    assert_error(
        "context Shop {\n value Pair<A, B> { first: A, second: B }\n fn f(pair: Pair<Int>): Int = 0\n}",
        "`Pair` takes 2 type arguments, for `Pair<A, B>`, found 1",
    );

    assert_error(
        "context Shop {\n fn first<Item>(items: List<Item>): Option<Item> = items.first()\n}",
        "a type parameter is a single capital letter, such as `T`, not `Item`",
    );

    assert_error(
        "context Shop {\n fn none<T>(): Option<T> = None\n fn f(): Int = {\n let x = none()\n 0\n }\n}",
        "can't work out `T` for `none` from what it's given",
    );

    // A template's body is checked as each instance, so a mistake shows when it is used.
    assert_error(
        "context Shop {\n fn twice<T>(x: T): T = x + x\n fn f(): Bool = twice(true)\n}",
        "can't do arithmetic on `Bool`",
    );
}

#[test]
fn checks_the_newer_text_list_and_result_methods() {
    assert_error(
        "context Shop {\n fn f(text: String): String = text.replace(\"a\", \"b\")\n}",
        "`replace` needs `import { replace } from Std.Text`",
    );

    assert_error(
        "context Shop {\n fn f(names: List<String>): String = names.join(\",\")\n}",
        "`join` needs `import { join } from Std.Text`",
    );

    assert_error(
        "context Shop {\n import { join } from Std.Text\n fn f(counts: List<Int>): String = counts.join(\",\")\n}",
        "`List<Int>` has no method `join`",
    );

    assert_error(
        "context Shop {\n fn f(flags: List<Bool>): List<Bool> = flags.sort()\n}",
        "`List<Bool>` has no method `sort`",
    );

    assert_error(
        "context Shop {\n fn f(flags: List<Bool>): List<Bool> = flags.sort_by(f -> f)\n}",
        "the lambda passed to `sort_by` must give back `Int`, found `Bool`",
    );

    // `[item] + list` joins lists; `[0] + bytes` still joins `Bytes`.
    let source = "context Shop {\n fn f(rest: List<Int>): List<Int> = [1] + rest + [2]\n fn g(data: Bytes): Bytes = [0] + data\n}";
    assert_eq!(errors(source), Vec::<String>::new());

    assert_error(
        "context Shop {\n fn f(rest: List<String>): List<String> = [1] + rest\n}",
        "expected `String`, found `Int`",
    );

    let source = "context Shop {\n error Late\n fn f(r: Result<Int, Late>): Bool = r.is_ok() && r.map(n -> n + 1).unwrap_or(0) > 1\n}";
    assert_eq!(errors(source), Vec::<String>::new());

    assert_error(
        "context Shop {\n error Late\n fn f(r: Result<Int, Late>): Result<Int, Late> = r.map_err(e -> 3)\n}",
        "the lambda passed to `map_err` must give back an error, found `Int`",
    );
}

#[test]
fn calls_methods_and_reads_fields_on_constants() {
    let constants = "const BIG: Int = 100\n\
                     const START: Position = Position { x: 3, y: 4 }\n\
                     const NAME: String = \"  croft  \"\n";

    let source = game(&format!(
        "{constants}fn label(): String = BIG.to_string()\n\
         fn sum(): Int = START.x + START.x.to_string().length() + NAME.trim().length()"
    ));
    assert_eq!(errors(&source), Vec::<String>::new());

    let source = game(&format!("{constants}fn label(): Int = BIG.to_string()"));
    assert_error(&source, "expected `Int`, found `String`");
}

/// A dotted path to a variant that isn't declared is reported wherever it is
/// used, not only after `or`.
#[test]
fn reports_a_dotted_variant_that_does_not_exist() {
    assert_error(
        &game("fn f(): Direction = Direction.West"),
        "`Direction` has no variant `West`",
    );

    assert_error(
        &game("fn f(): Direction = Compass.North"),
        "can't find `Compass.North` here",
    );

    assert_error(
        &game("enum Move {\n Step(steps: Int)\n}\nfn f(): Move = Move.Jump(steps: 2)"),
        "`Move` has no variant `Jump`",
    );
}

/// A body that gives back the wrong type is reported at the value it gives
/// back, the last line of its block, as other languages do, not at its `{`.
#[test]
fn reports_a_wrong_result_at_the_value_given_back() {
    let source = "context Words {\n\
                  fn count(): Int = {\n\
                  let words = [\"a\"]\n\
                  words\n\
                  }\n\
                  fn first(): Int = {\n\
                  let n = 1\n\
                  {\n\
                  \"one\"\n\
                  }\n\
                  }\n\
                  }";

    let file = croft_syntax::parse(source, croft_syntax::SourceId(0)).expect("valid syntax");
    let errors = crate::check(vec![file], None).expect_err("two mistakes");

    let found: Vec<(u32, u32, &str)> = (errors.iter())
        .map(|e| (e.span.line, e.span.column, e.message.as_str()))
        .collect();

    assert_eq!(
        found,
        [
            (4, 1, "expected `Int`, found `List<String>`"),
            (9, 1, "expected `Int`, found `String`"),
        ]
    );
}

/// A mistake in one declaration doesn't hide mistakes in the bodies of
/// others: every one is reported at once, as it would be after fixing it.
#[test]
fn reports_body_mistakes_alongside_a_declaration_mistake() {
    let source = "context Map {\n\
                  enum Direction { North, South }\n\
                  value Spot { facing: Directon }\n\
                  fn north(): Direction = Direction.Nope\n\
                  }";

    assert_eq!(
        super::errors(source),
        [
            "can't find a type named `Directon`",
            "`Direction` has no variant `Nope`",
        ]
    );
}

/// The body of a declaration with a mistake of its own isn't checked, and a
/// call to it isn't reported for the same mistake.
#[test]
fn reports_a_faulty_declaration_once() {
    let source = "context Map {\n\
                  fn count(n: Int): Nonsense = n\n\
                  fn twice(n: Int): Int = count(n) + count(n)\n\
                  fn wrong(): Int = \"three\"\n\
                  }";

    assert_eq!(
        super::errors(source),
        [
            "can't find a type named `Nonsense`",
            "expected `Int`, found `String`",
        ]
    );
}

/// An identity whose type can't be found takes anything, so its uses aren't
/// reported for the same mistake, and a lambda passed to something unknown
/// isn't reported as a lambda in the wrong place.
#[test]
fn reports_nothing_more_for_a_faulty_identity_or_an_unknown_result() {
    let source = "context Map {\n\
                  identity SpotId for Spot: Inx\n\
                  aggregate Spot { id: SpotId }\n\
                  fn first(): SpotId = 1\n\
                  error Small\n\
                  fn count(n: Inx): Result<Int, Small> = Ok(1)\n\
                  fn named(n: Int): Result<String, Small> = count(n).map(v -> \"n\")\n\
                  }";

    assert_eq!(
        super::errors(source),
        [
            "identity `SpotId` must be an `Int` or a `String`",
            "can't find a type named `Inx`",
        ]
    );
}
