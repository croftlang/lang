/**
 * @file Tree-sitter grammar for the Croft language.
 *
 * It follows the parser in crates/croft_syntax/src/parser. Two things there
 * depend on line breaks, which tree-sitter treats as plain whitespace:
 *
 * - The compiler ends an expression at a new line, except before `.` and
 *   `?`. Here a binary operator or `(` at the start of a line carries the
 *   expression on. Code written that way is rare, and the compiler reads it
 *   as two statements.
 * - The compiler reads `{` after a name in an `if` or `match` condition as
 *   the start of the block, never a struct. Here both readings are tried and
 *   the one that parses is kept.
 */

/// <reference types="tree-sitter-cli/dsl" />
// @ts-check

// The same order as `binary_operator` in parser/expression.rs. Bit operators
// bind tighter than comparisons, unlike in C.
const PREC = {
  lambda: -1,
  or_else: 0,
  or: 1,
  and: 2,
  equality: 3,
  comparison: 4,
  bit_or: 5,
  bit_xor: 6,
  bit_and: 7,
  shift: 8,
  additive: 9,
  multiplicative: 10,
  unary: 11,
  try: 12,
  postfix: 13,
};

// crates/croft_syntax/src/keyword.rs. A field name after `.` or in a struct can
// be any of these: `rule.match`, `Shape { struct: 3 }`.
const KEYWORDS = [
  'module', 'import', 'struct', 'enum', 'error', 'const',
  'invariant', 'fn', 'signature', 'let', 'mut', 'loop', 'break', 'spawn', 'if', 'match', 'native', 'or',
  'true', 'false',
];

module.exports = grammar({
  name: 'croft',

  extras: $ => [/\s/, $.comment],

  word: $ => $.identifier,

  conflicts: $ => [
    // `if x == Foo {`: a struct, or the end of the condition.
    [$._expression, $.record_expression],
    // `Err(other` in a pattern: a binding, or a pattern of its own.
    [$.pattern, $._name],
  ],

  rules: {
    // A file may start with `module snake`, its header line, and the rest of
    // the file is that module's. Files with the same header line form one
    // module. A file without one is in the root module.
    source_file: $ => seq(
      optional($.module_header),
      repeat(seq($._module_item, optional(','))),
    ),

    // `// ...` to the end of the line, or `/* ... */`, which ends at the first
    // `*/` as in C, so block comments don't nest.
    comment: _ => token(choice(
      seq('//', /[^\n]*/),
      seq('/*', /[^*]*\*+([^/*][^*]*\*+)*/, '/'),
    )),

    // Files and modules.

    // `module snake`, or `module std.text` for a standard module.
    module_header: $ => seq('module', field('name', $.path)),

    _module_item: $ => choice(
      $.import_declaration,
      $.decorated_declaration,
      $._declaration,
    ),

    _declaration: $ => choice(
      $.struct_declaration,
      $.enum_declaration,
      $.error_declaration,
      $.const_declaration,
      $.function_declaration,
      $.signature_declaration,
      $.channel_declaration,
      $.let_declaration,
    ),

    // A declaration with decorator lines above it, several to a line with
    // commas between them, as in `@export, @io`. `@export` makes it visible
    // outside its module, `@extern` lets C outside the program call a
    // function, `@io` lets a function reach ports and module state,
    // `@port` makes a function with no body a port, `@adapter(snake.tile)`
    // fills one, `@task` lets `spawn` start a function, and `@constraint`
    // makes a function a constraint, such as `OnGrid(position: Position):
    // Bool`, used in types as `Position & OnGrid`. The compiler checks the
    // names; any name parses here. Tree-sitter doesn't see line breaks, so
    // the compiler also checks that decorators are on their own lines and
    // that those sharing one have commas.
    decorated_declaration: $ => seq(
      field('decorator', $.decorator),
      repeat(seq(optional(','), field('decorator', $.decorator))),
      field('declaration', $._declaration),
    ),

    // `@export`, or `@adapter(console.print)` with arguments: names, dotted
    // names and literals, and named arguments such as `native: ["desktop.c"]`
    // and `libraries: ["sdl3"]` after an adapter's port.
    decorator: $ => seq('@', field('name', $.identifier), optional(field('arguments', $.arguments))),

    // `import { Screen, Controls, Key } from snake`
    import_declaration: $ => seq('import', $.import_list, 'from', field('from', $.path)),

    // `{ Controls, Screen as screen }`: the names an `import` brings in.
    import_list: $ => seq('{', repeat(seq($.imported_name, optional(','))), '}'),

    imported_name: $ => seq($.path, optional(seq('as', field('alias', $.identifier)))),

    path: $ => prec.right(seq($._name, repeat(seq('.', $._name)))),

    // Data.

    // `struct Position { column: Int, row: Int }`, or a single-value type
    // such as `struct Score: Int & Range(0, 999)`.
    struct_declaration: $ => seq(
      'struct',
      field('name', $._type_name),
      optional(field('type_parameters', $.type_parameters)),
      choice(
        seq(':', field('type', $.type), optional(field('constraints', $._plain_constraints_node))),
        field('body', $.record_body),
      ),
    ),

    // Fields and invariants, separated by commas or new lines.
    record_body: $ => seq('{', repeat(seq(choice($.field_declaration, $.invariant), optional(','))), '}'),

    // `heading: Direction`, `score: Int & Range(0, 999)`, or a field with a
    // starting value, `cancelled: Bool = false`.
    field_declaration: $ => prec.right(seq(
      field('name', $._name),
      ':',
      field('type', $.type),
      optional(field('constraints', $._plain_constraints_node)),
      optional(seq('=', field('value', $._expression))),
    )),

    enum_declaration: $ => seq(
      'enum',
      field('name', $._type_name),
      '{',
      repeat(seq(choice($.enum_spread, $.enum_variant), optional(','))),
      '}',
    ),

    // `..Direction` in an enum takes in every variant of another enum, and
    // `..Overbooked` in an error takes in another error.
    enum_spread: $ => seq('..', field('type', $.path)),

    // `Coins(count: Int & Range(1, 99))` or `Up`
    enum_variant: $ => seq(
      field('name', $.identifier),
      optional(seq('(', repeat(seq($.field_declaration, optional(','))), ')')),
    ),

    // An error is its own declaration, and only an error can be a `Result`'s
    // error type. It has fields, `error Overbooked { requested: Int }`, or
    // none, `error Closed`, or variants and spreads of other errors,
    // `error FerryError { Cancelled, NoSailing(route: Route), ..Overbooked }`,
    // never both fields and variants. An empty `{}` reads as no fields.
    error_declaration: $ => seq(
      'error',
      field('name', $._type_name),
      optional(choice(
        field('body', alias($._error_fields, $.record_body)),
        field('variants', $.error_variants),
      )),
    ),

    // `{ requested: Int }`: an error's fields. Unlike a struct's, they take
    // no invariants.
    _error_fields: $ => seq('{', repeat(seq($.field_declaration, optional(','))), '}'),

    // `{ Cancelled, NoSailing(route: Route), ..Overbooked }`
    error_variants: $ => seq(
      '{',
      repeat1(seq(choice($.enum_spread, $.enum_variant), optional(','))),
      '}',
    ),

    const_declaration: $ => prec.right(seq(
      'const',
      field('name', $.identifier),
      ':',
      field('type', $.type),
      optional(field('constraints', $._plain_constraints_node)),
      '=',
      field('value', $._expression),
    )),

    // `invariant SeatsForDrivers`. It has no `or`: making a struct can't
    // fail, so an invariant must hold.
    invariant: $ => seq('invariant', field('constraint', $.constraint_use)),

    // Constraints.

    // `& Range(1, MAX_PASSENGERS) or Overbooked { requested }` on a
    // parameter. Each constraint may end with the error a broken one fails
    // the call with. Only a parameter's constraints take one, including
    // those inside its type arguments: `List<Int & Even or OddDose>`.
    constraints: $ => repeat1(seq('&', $.constraint_use, optional($.constraint_error))),

    // `& Length(1, MOST_CELLS) & Unique` everywhere else a type takes
    // constraints: fields, constants, `let`s, results, channels, loop
    // counters, single-value types and their type arguments. No `or` here.
    _plain_constraints: $ => repeat1(seq('&', $.constraint_use)),

    _plain_constraints_node: $ => alias($._plain_constraints, $.constraints),

    // `Range(1, 20)`, `AtLeast(low)` or `OnGrid`
    constraint_use: $ => prec.right(seq(
      field('name', $.path),
      optional(field('arguments', $.arguments)),
    )),

    // The error a broken constraint fails the call with: the `or Overdosed`
    // in `& Overdose(4000) or Overdosed`. A `&` after the error starts the
    // next constraint, so the error ends there. It also ends before any
    // operator that binds more loosely than `&`.
    constraint_error: $ => prec.left(PREC.bit_and, seq('or', field('error', $._expression))),

    // Functions and module state.

    // `fn moved(snake: Snake): Snake { ... }`, its body in braces with the
    // last line as the result. A function with no body, such as
    // `@port fn pressed(): Option<Key>`, is a port. Only the name is required.
    function_declaration: $ => prec.right(seq(
      'fn',
      field('name', $._name),
      optional(field('type_parameters', $.type_parameters)),
      optional(field('parameters', $.parameters)),
      optional(seq(
        ':',
        field('return_type', $.type),
        optional(field('return_constraints', $._plain_constraints_node)),
      )),
      optional(field('body', $.block)),
    )),

    // `signature Handler(request: Request): Response`: a named signature, a
    // function type, written as a `fn` line with `signature` in place of `fn`
    // and no body. `signature` is only special here, so it's still a name
    // everywhere else.
    signature_declaration: $ => prec.right(seq(
      'signature',
      field('name', $._type_name),
      optional(field('type_parameters', $.type_parameters)),
      field('parameters', $.parameters),
      optional(seq(
        ':',
        field('return_type', $.type),
        optional(field('return_constraints', $._plain_constraints_node)),
      )),
    )),

    // `(snake: Snake, direction: Direction)`
    parameters: $ => seq('(', optional(seq(
      $.parameter,
      repeat(seq(',', $.parameter)),
      optional(','),
    )), ')'),

    // `damage: Int & Range(1, 20)`. A constraint may read the parameters
    // before it: `high: Int & AtLeast(low)`.
    parameter: $ => seq(
      field('name', $._name),
      ':',
      field('type', alias($._parameter_type, $.type)),
      repeat(seq('or', field('type', alias($._parameter_type, $.type)))),
      optional(field('constraints', $.constraints)),
    ),

    // `let mut keys: List<Key> & Length(0, 40) = [...]` at module level:
    // state that any `@io` function in the module can read and change.
    let_declaration: $ => prec.right(seq(
      'let',
      'mut',
      field('name', $._name),
      optional(seq(
        ':',
        field('type', $.type),
        optional(field('constraints', $._plain_constraints_node)),
      )),
      '=',
      field('value', $._expression),
    )),

    // `channel quotes: Channel<Quote> & Length(0, 4)`: the message type goes
    // in brackets after `Channel`, with constraints of its own if it needs
    // them, and the `Length` after says how many messages it holds.
    // `channel` is only special here, so it's still a name everywhere else.
    channel_declaration: $ => seq(
      'channel',
      field('name', $.identifier),
      ':',
      field('type', alias($._channel_type, $.type)),
      field('constraints', $._plain_constraints_node),
    ),

    _channel_type: $ => seq(
      alias('Channel', $.type_identifier),
      field('arguments', alias($._channel_message, $.type_arguments)),
    ),

    _channel_message: $ => seq('<', $._type_argument, '>'),

    // Types.

    // `Int`, `snake.Key`, `List<Position>`, `Result<Game, Crash>`, `String<32>`
    type: $ => prec.right(seq(
      typeName($),
      repeat(seq('.', typeName($))),
      optional(field('arguments', $.type_arguments)),
    )),

    type_arguments: $ => seq(
      '<',
      choice($.integer, seq($._type_argument, repeat(seq(',', $._type_argument)))),
      '>',
    ),

    // `Int`, or `String & Length(0, 8)`: a type argument may have
    // constraints of its own.
    _type_argument: $ => seq(
      $.type,
      optional(field('constraints', $._plain_constraints_node)),
    ),

    // A parameter's type is written the same way, but the constraints in
    // its type arguments may end with an error too:
    // `doses: List<Int & Even or OddDose>`.
    _parameter_type: $ => prec.right(seq(
      typeName($),
      repeat(seq('.', typeName($))),
      optional(field('arguments', alias($._parameter_type_arguments, $.type_arguments))),
    )),

    _parameter_type_arguments: $ => seq(
      '<',
      choice($.integer, seq($._parameter_type_argument, repeat(seq(',', $._parameter_type_argument)))),
      '>',
    ),

    _parameter_type_argument: $ => seq(
      alias($._parameter_type, $.type),
      optional(field('constraints', alias($._nested_constraints, $.constraints))),
    ),

    // Constraints inside a parameter's type arguments. The error after `or`
    // is a name, a variant with its values in brackets or a struct literal,
    // so that the `>>` closing two type arguments isn't read as a shift:
    // `Map<Day, List<Int & Even or OddDose>>`.
    _nested_constraints: $ => repeat1(seq(
      '&',
      $.constraint_use,
      optional(alias($._nested_constraint_error, $.constraint_error)),
    )),

    _nested_constraint_error: $ => seq('or', field('error', choice(
      $.path,
      alias($._nested_error_call, $.call_expression),
      alias($._nested_error_record, $.record_expression),
    ))),

    _nested_error_call: $ => seq(field('function', $.path), field('arguments', $.arguments)),

    _nested_error_record: $ => seq(field('name', $.path), field('fields', $.field_values)),

    type_parameters: $ => seq(
      '<',
      alias($.identifier, $.type_identifier),
      repeat(seq(',', alias($.identifier, $.type_identifier))),
      '>',
    ),

    // Expressions.

    _expression: $ => choice(
      $._name,
      $.integer,
      $.float,
      $.string,
      $.boolean,
      $.parenthesized_expression,
      $.block,
      $.list_expression,
      $.map_expression,
      $.if_expression,
      $.match_expression,
      $.loop_expression,
      $.break_expression,
      $.spawn_expression,
      $.native_call,
      $.lambda_expression,
      $.field_expression,
      $.call_expression,
      $.try_expression,
      $.copy_expression,
      $.record_expression,
      $.unary_expression,
      $.binary_expression,
    ),

    binary_expression: $ => {
      const table = [
        [PREC.or_else, 'or'],
        [PREC.or, '||'],
        [PREC.and, '&&'],
        [PREC.equality, choice('==', '!=')],
        [PREC.comparison, choice('<', '<=', '>', '>=')],
        [PREC.bit_or, '|'],
        [PREC.bit_xor, '^'],
        [PREC.bit_and, '&'],
        [PREC.shift, choice('<<', '>>')],
        [PREC.additive, choice('+', '-')],
        [PREC.multiplicative, choice('*', '/', '%')],
      ];
      return choice(...table.map(([precedence, operator]) => prec.left(/** @type {number} */ (precedence), seq(
        field('left', $._expression),
        field('operator', /** @type {RuleOrLiteral} */ (operator)),
        field('right', $._expression),
      ))));
    },

    unary_expression: $ => prec(PREC.unary, seq(
      field('operator', choice('!', '-', '~')),
      field('operand', $._expression),
    )),

    try_expression: $ => prec(PREC.try, seq($._expression, '?')),

    field_expression: $ => prec(PREC.postfix, seq(
      field('value', $._expression),
      '.',
      field('field', fieldName($)),
    )),

    call_expression: $ => prec(PREC.postfix, seq(
      field('function', $._expression),
      field('arguments', $.arguments),
    )),

    // `{ ..game, snake: moved, food }`: a copy of `game` with the fields
    // named after it changed. The spread comes first.
    copy_expression: $ => seq(
      '{',
      '..',
      field('value', $._expression),
      optional(','),
      repeat(seq($.field_value, optional(','))),
      '}',
    ),

    // `Position { column: 0, row: 0 }` or `snake.Position { ... }`
    record_expression: $ => prec.dynamic(1, seq(
      field('name', choice($._name, $.field_expression)),
      field('fields', $.field_values),
    )),

    // `(game, Direction.Up)` or `(low: 0, high: 9)`
    arguments: $ => seq('(', optional(seq(
      $._argument,
      repeat(seq(',', $._argument)),
      optional(','),
    )), ')'),

    _argument: $ => choice($.named_argument, $._expression),

    // `amount: 100`, or `native: ["desktop.c"]` on an adapter, whose name
    // is a keyword everywhere else.
    named_argument: $ => prec.right(seq(
      field('name', choice($._name, alias('native', $.identifier))),
      ':',
      field('value', $._expression),
    )),

    // `{ column: 6, row: 2 }`, or `{ column }` for `{ column: column }`
    field_values: $ => seq('{', repeat(seq($.field_value, optional(','))), '}'),

    field_value: $ => prec.right(seq(
      field('name', fieldName($)),
      optional(seq(':', field('value', $._expression))),
    )),

    parenthesized_expression: $ => seq('(', $._expression, ')'),

    // `{ ... }`: one statement per line, the last line being the result.
    block: $ => seq('{', repeat($._statement), '}'),

    _statement: $ => choice($.let_statement, $.assignment_statement, $._expression),

    // `let items: List<Int> & Length(0, 200) = []`, or `let mut total = 0`
    // for a local that assignments can change.
    let_statement: $ => prec.right(seq(
      'let',
      optional('mut'),
      field('name', $._name),
      optional(seq(
        ':',
        field('type', $.type),
        optional(field('constraints', $._plain_constraints_node)),
      )),
      '=',
      field('value', $._expression),
    )),

    // `total = total + 1` or `game.snake.heading = Direction.Up`: changes a
    // `let mut`, or a field of one. It's a statement, never a value.
    assignment_statement: $ => prec.right(seq(
      field('target', choice($._name, $.field_expression)),
      '=',
      field('value', $._expression),
    )),

    // `if condition { ... }`: a guard with no `else`.
    if_expression: $ => seq('if', field('condition', $._expression), field('body', $.block)),

    // `match food { Some(spot) -> spot == position  None -> false }`
    match_expression: $ => seq(
      'match',
      field('subject', $._expression),
      '{',
      repeat(seq($.match_arm, optional(','))),
      '}',
    ),

    match_arm: $ => prec.right(seq(field('pattern', $.pattern), '->', field('value', $._expression))),

    // `Coins(count)`, `Item.Gold(amount)`, `None` or `_`, with a binding or
    // a pattern for each field in the brackets: `Err(FileError.NotFound)`.
    // A plain name there is a binding here; the compiler reads it as a
    // variant when the field's type has one by that name, as in `Err(NotFound)`.
    // A struct's fields are named in braces: `HitWall { at }`.
    // A whole number, such as `0` or `-1`, matches an `Int`, at any depth.
    pattern: $ => choice(
      field('number', choice($.integer, alias($._negative_integer, $.integer))),
      seq(
        field('name', $.path),
        optional(choice(
          seq(
            '(',
            repeat(seq(choice(prec(1, nameAs($, 'binding')), field('argument', $.pattern)), optional(','))),
            ')',
          ),
          field('fields', $.field_patterns),
        )),
      ),
    ),

    // `{ reason, at: when }`: each field binds its own name, or what comes
    // after `:`, which can be a pattern such as `0`. Every field must be
    // named unless `..` at the end skips the rest: `{ vehicles: 0, .. }`.
    field_patterns: $ => seq(
      '{',
      repeat(seq($.field_pattern, optional(','))),
      optional($.rest_pattern),
      '}',
    ),

    rest_pattern: _ => '..',

    field_pattern: $ => seq(
      field('name', fieldName($)),
      optional(seq(':', choice(prec(1, nameAs($, 'binding')), field('pattern', $.pattern)))),
    ),

    // `loop { ... }` or `loop (let i: Int & Range(0, 99)) { ... }`
    loop_expression: $ => seq('loop', optional(field('counter', $.loop_counter)), field('body', $.block)),

    loop_counter: $ => seq(
      '(',
      'let',
      field('name', $._name),
      ':',
      field('type', $.type),
      optional(field('constraints', $._plain_constraints_node)),
      ')',
    ),

    break_expression: _ => 'break',

    // `spawn answer(request)`: starts a `@task` function as a task of its own.
    spawn_expression: $ => prec.right(seq('spawn', field('call', $._expression))),

    // `native text_tile(column, row, tile)`, only in an `@adapter` function.
    native_call: $ => seq('native', field('function', $.identifier), field('arguments', $.arguments)),

    // `cell -> cell.row > 0`
    // `e -> e.id`, or `(total, item) -> total + item` with its parameters in brackets.
    lambda_expression: $ => prec.right(PREC.lambda, seq(
      choice(field('parameter', $._name), $._lambda_parameters),
      '->',
      field('body', $._expression),
    )),

    // `(total, item)`, before `->`. A single parameter is written without
    // brackets, so `(item) -> item` is not a lambda.
    _lambda_parameters: $ => seq(
      '(',
      field('parameter', $._name),
      repeat1(seq(',', field('parameter', $._name))),
      ')',
    ),

    // `[a, b]`, `[]`
    list_expression: $ => seq('[', optional(seq(
      $._expression,
      repeat(seq(',', $._expression)),
      optional(','),
    )), ']'),

    // `[key: value, ...]` or `[:]`
    map_expression: $ => seq('[', choice(
      ':',
      seq($.map_entry, repeat(seq(',', $.map_entry)), optional(',')),
    ), ']'),

    map_entry: $ => prec.right(seq(field('key', $._expression), ':', field('value', $._expression))),

    // Names and literals.

    // A name. `from` is a keyword only after `import { ... }`, and `error`
    // and `signature` only where a declaration starts; elsewhere, such as a
    // parameter called `from` or `signature`, each is a name.
    _name: $ => choice(
      $.identifier,
      alias('from', $.identifier),
      alias('channel', $.identifier),
      alias('error', $.identifier),
      alias('signature', $.identifier),
    ),

    _type_name: $ => typeName($),

    identifier: _ => /[\p{L}_][\p{L}\p{N}_]*/,

    integer: _ => token(choice(/0x[0-9A-Fa-f_]+/, /0b[01_]+/, /[0-9][0-9_]*/)),

    // `-1` in a pattern, read as one token so that a pattern starting with
    // `-` on the line after an arm starts a new arm, rather than taking
    // away from the arm's value above it: `0 -> 1` then `-1 -> 2`.
    _negative_integer: _ => token(seq('-', choice(/0x[0-9A-Fa-f_]+/, /0b[01_]+/, /[0-9][0-9_]*/))),

    // `2.5`, or a number with an exponent such as `1.5e-3` or `1e9`.
    float: _ => token(choice(
      /[0-9][0-9_]*\.[0-9][0-9_]*/,
      /[0-9][0-9_]*(\.[0-9][0-9_]*)?[eE][+-]?[0-9_]*[0-9][0-9_]*/,
    )),

    // `"Hello, {name}"`. A string can run over several lines and keeps its
    // text as written. The compiler knows seven escapes: \n, \r, \t, \", \\,
    // \{ and \}. A `}` on its own is text.
    string: $ => seq(
      '"',
      repeat(choice(
        token.immediate(prec(1, /[^"\\{]+/)),
        $.escape_sequence,
        $.interpolation,
      )),
      token.immediate('"'),
    ),

    // `{count + 1}` in a string: any expression, its value written into the
    // text, and format codes after a `:` if it likes, as in `{energy:.9}`.
    interpolation: $ => seq(
      token.immediate('{'),
      $._expression,
      optional(seq(':', $.format_codes)),
      '}',
    ),

    // The codes after a value's `:`, such as `.9` or `*^8`, up to its `}`.
    format_codes: _ => token.immediate(/[^}"\n]+/),

    escape_sequence: _ => token.immediate(/\\[nrt"\\{}]/),

    boolean: _ => choice('true', 'false'),
  },
});

/**
 * A name, shown as the node `kind`.
 *
 * @param {GrammarSymbols<string>} $
 * @param {string} kind
 */
function nameAs($, kind) {
  return alias($.identifier, $[kind]);
}

/**
 * A name in a type position: `snake.Key`, `List`.
 *
 * @param {GrammarSymbols<string>} $
 */
function typeName($) {
  return nameAs($, 'type_identifier');
}

/**
 * A field's name after `.` or in a record, where a keyword is a name too.
 *
 * @param {GrammarSymbols<string>} $
 */
function fieldName($) {
  return choice(
    alias($.identifier, $.field_identifier),
    ...KEYWORDS.map(keyword => alias(keyword, $.field_identifier)),
  );
}
