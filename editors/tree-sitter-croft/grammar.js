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
 *   the start of the block, never a record. Here both readings are tried and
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

// crates/croft_syntax/src/keyword.rs. A field name after `.` or in a record can
// be any of these: `score.value`, `Score { value: 3 }`.
const KEYWORDS = [
  'module', 'import', 'value', 'enum', 'const', 'constraint', 'signature',
  'invariant', 'error', 'fn', 'service', 'port', 'adapter', 'let', 'set', 'loop',
  'break', 'spawn', 'if', 'match', 'with', 'where', 'each', 'calls', 'native', 'or',
  'true', 'false',
];

module.exports = grammar({
  name: 'croft',

  extras: $ => [/\s/, $.comment],

  word: $ => $.identifier,

  conflicts: $ => [
    // `if x == Foo {`: a record, or the end of the condition.
    [$._expression, $.record_expression],
    // `where Range(0, 9), next: Int`: another constraint, or the next field.
    [$.where_clause],
    // `calls { Screen }` then `from != to` on the next line: the module the
    // ports come from, or a contract line about a parameter called `from`.
    [$.calls_clause],
    // `Err(other` in a pattern: a binding, or a pattern of its own.
    [$.pattern, $._name],
  ],

  rules: {
    // A file may start with `module snake`, its header line, and the rest of
    // the file is that module's. Files with the same header line form one
    // module. A file without one is in the root module. The file can end in a
    // `service` or `adapter` header line, which claims the rest of it.
    source_file: $ => seq(
      optional($.module_header),
      repeat(seq($._module_item, optional(','))),
      optional(choice(
        alias($._service_header, $.service_declaration),
        alias($._adapter_header, $.adapter_declaration),
        alias($._decorated_header, $.decorated_declaration),
      )),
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
      $.value_declaration,
      $.enum_declaration,
      $.error_declaration,
      $.const_declaration,
      $.constraint_declaration,
      $.function_declaration,
      $.service_declaration,
      $.port_declaration,
      $.adapter_declaration,
      $.channel_declaration,
    ),

    // A declaration with decorator lines above it: `@export` makes it
    // visible outside its module.
    decorated_declaration: $ => seq($._decorators, field('declaration', $._declaration)),

    // A `service` or `adapter` header line with decorators above it.
    _decorated_header: $ => seq($._decorators, field('declaration', choice(
      alias($._service_header, $.service_declaration),
      alias($._adapter_header, $.adapter_declaration),
    ))),

    // An operation in a service, port or adapter with decorators above it.
    _decorated_function: $ => seq($._decorators, field('declaration', $.function_declaration)),

    _decorators: $ => repeat1(field('decorator', $.decorator)),

    // `@export`, or `@adapter(console.print)` with arguments: names, dotted
    // names and literals.
    decorator: $ => seq('@', field('name', $.identifier), optional(field('arguments', $.arguments))),

    // `import { Screen, Controls, Key } from snake`
    import_declaration: $ => seq('import', $.import_list, 'from', field('from', $.path)),

    // `{ Controls, Screen as screen }`: the names an `import` or `calls` brings in.
    import_list: $ => seq('{', repeat(seq($.imported_name, optional(','))), '}'),

    imported_name: $ => seq($.path, optional(seq('as', field('alias', $.identifier)))),

    path: $ => prec.right(seq($._name, repeat(seq('.', $._name)))),

    // Data.

    // `value Position { x: Int, y: Int }` or `value Score: Int where Range(0, 999)`
    value_declaration: $ => seq(
      'value',
      field('name', $._type_name),
      optional(field('type_parameters', $.type_parameters)),
      choice(
        seq(':', field('type', $.type), optional(field('constraints', $.where_clause))),
        field('body', $.record_body),
      ),
    ),

    // Fields and invariants, separated by commas or new lines.
    record_body: $ => seq('{', repeat(seq(choice($.field_declaration, $.invariant), optional(','))), '}'),

    // `heading: Direction` or `score: Int where Range(0, 999)`
    field_declaration: $ => prec.right(seq(
      field('name', $._name),
      ':',
      field('type', $.type),
      optional(field('constraints', $.where_clause)),
      optional(seq('=', field('value', $._expression))),
    )),

    field_list: $ => seq('{', repeat(seq($.field_declaration, optional(','))), '}'),

    enum_declaration: $ => seq(
      'enum',
      field('name', $._type_name),
      '{',
      repeat(seq(choice($.enum_include, $.enum_variant), optional(','))),
      '}',
    ),

    enum_include: $ => seq('include', $.path),

    // `Coins(count: Int where Range(1, 99))` or `Up`
    enum_variant: $ => seq(
      field('name', $.identifier),
      optional(seq('(', repeat(seq($.field_declaration, optional(','))), ')')),
    ),

    error_declaration: $ => seq('error', field('name', $._type_name), optional(field('fields', $.field_list))),

    const_declaration: $ => prec.right(seq(
      'const',
      field('name', $.identifier),
      ':',
      field('type', $.type),
      optional(field('constraints', $.where_clause)),
      '=',
      field('value', $._expression),
    )),

    // `invariant ExitClear or ExitBlocked`
    invariant: $ => prec.right(seq(
      'invariant',
      field('constraint', $.constraint_use),
      optional(seq('or', field('error', $._expression))),
    )),

    // Constraints.

    // `where Length(1, MOST_CELLS), each OnGrid`
    where_clause: $ => seq(
      'where',
      $.constraint_use,
      optional($.constraint_error),
      repeat(seq(',', $.constraint_use, optional($.constraint_error))),
    ),

    // `Range(1, 20)`, `OnGrid` or `each OnGrid`
    constraint_use: $ => prec.right(seq(
      optional('each'),
      field('name', $.path),
      optional(field('arguments', $.arguments)),
    )),

    // On a parameter, the error a broken constraint fails the call with:
    // the `or Overdosed` in `where Overdose(4000) or Overdosed`.
    constraint_error: $ => prec.right(seq('or', field('error', $._expression))),

    // `constraint OnGrid(position: Position) = position.column < COLUMNS`
    constraint_declaration: $ => prec.right(seq(
      'constraint',
      field('name', $.identifier),
      field('parameters', $.parameters),
      '=',
      field('body', $._expression),
    )),

    // Functions and behaviour.

    // `service Play { calls { Screen }  fn play() = ... }`: its operations,
    // and its `calls` for operations that list none. `croft fmt` puts
    // `calls` first. An operation with `@export` above it is visible outside
    // the module when the service has `@export` too.
    service_declaration: $ => seq(
      'service',
      field('name', $._type_name),
      '{',
      repeat(seq($._service_member, optional(','))),
      '}',
    ),

    // `service Play` as a header line: the rest of the file is its operations.
    _service_header: $ => prec.right(seq(
      'service',
      field('name', $._type_name),
      repeat(seq($._service_member, optional(','))),
    )),

    // What a service holds, in any order.
    _service_member: $ => choice(
      $.calls_clause,
      $.function_declaration,
      alias($._decorated_function, $.decorated_declaration),
    ),

    // Anything with a signature. Only the name is required.
    function_declaration: $ => $._signature,

    _signature: $ => prec.right(seq(
      field('kind', choice('fn', 'signature')),
      field('name', $._name),
      optional(field('type_parameters', $.type_parameters)),
      optional(field('parameters', $.parameters)),
      optional(seq(
        ':',
        field('return_type', $.type),
        optional(field('return_constraints', $.where_clause)),
      )),
      optional(field('contract', $.contract)),
      optional(seq('=', field('body', $._expression))),
    )),

    // `(snake: Snake, direction: Direction)`. In an adapter, types can be
    // left out: `fn tile(column, row, tile) = ...`.
    parameters: $ => seq('(', optional(seq(
      $.parameter,
      repeat(seq(',', $.parameter)),
      optional(','),
    )), ')'),

    parameter: $ => seq(
      field('name', $._name),
      optional(seq(':', field('type', $.type), repeat(seq('or', field('type', $.type))))),
      optional(field('constraints', $.where_clause)),
    ),

    // Constraints, on a parameter or on their own line, and the ports a body `calls`.
    contract: $ => seq('{', repeat(seq(choice($.calls_clause, $.parameter_constraint, $._expression), optional(','))), '}'),

    // `damage where Range(1, 20)`, in a contract.
    parameter_constraint: $ => seq(field('name', $._name), field('constraints', $.where_clause)),

    // `calls { Random as random } from std.random`, or without `from` for a port already in scope.
    calls_clause: $ => seq(
      'calls',
      $.import_list,
      optional(seq('from', field('from', $.path))),
    ),

    // Ports and adapters.

    port_declaration: $ => seq('port', field('name', $._type_name), '{', repeat(seq($._operation, optional(','))), '}'),

    _operation: $ => choice($.function_declaration, alias($._decorated_function, $.decorated_declaration)),

    // `adapter TextScreen for Screen { ... }`
    adapter_declaration: $ => seq(
      'adapter',
      field('name', $._type_name),
      'for',
      field('port', $.path),
      '{',
      repeat(seq(choice($._operation, $.field_declaration), optional(','))),
      '}',
    ),

    // `adapter FixedRandom for Random` as a header line: the rest of the file
    // is its fields and operations.
    _adapter_header: $ => prec.right(seq(
      'adapter',
      field('name', $._type_name),
      'for',
      field('port', $.path),
      repeat(seq(choice($._operation, $.field_declaration), optional(','))),
    )),

    // `channel Orders: Order where Length(0, 8)`. `channel` is only special
    // here, so it's still a name everywhere else.
    channel_declaration: $ => seq(
      'channel',
      field('name', $._type_name),
      ':',
      field('type', $.type),
      field('constraints', $.where_clause),
    ),

    // Types.

    // `Int`, `snake.Key`, `List<Position>`, `Result<Game, Crash>`, `String<32>`
    type: $ => prec.right(seq(
      typeName($),
      repeat(seq('.', typeName($))),
      optional(field('arguments', $.type_arguments)),
    )),

    type_arguments: $ => seq('<', choice($.integer, seq($.type, repeat(seq(',', $.type)))), '>'),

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
      $.with_expression,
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

    // `game with { snake: moved }`
    with_expression: $ => prec(PREC.postfix, seq(
      field('value', $._expression),
      'with',
      field('fields', $.field_values),
    )),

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

    named_argument: $ => prec.right(seq(field('name', $._name), ':', field('value', $._expression))),

    // `{ column: 6, row: 2 }`, or `{ column }` for `{ column: column }`
    field_values: $ => seq('{', repeat(seq($.field_value, optional(','))), '}'),

    field_value: $ => prec.right(seq(
      field('name', fieldName($)),
      optional(seq(':', field('value', $._expression))),
    )),

    parenthesized_expression: $ => seq('(', $._expression, ')'),

    // `{ ... }`: one statement per line, the last line being the result.
    block: $ => seq('{', repeat($._statement), '}'),

    _statement: $ => choice($.let_statement, $.set_statement, $._expression),

    // `let items: List<Int> where Length(0, 200) = []`
    let_statement: $ => prec.right(seq(
      'let',
      field('name', $._name),
      optional(seq(':', field('type', $.type))),
      optional(field('constraints', $.where_clause)),
      '=',
      field('value', $._expression),
    )),

    set_statement: $ => prec.right(seq('set', field('name', $._name), '=', field('value', $._expression))),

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
    // An error's fields can be named in braces instead: `Blocked { reason, at }`.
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

    // `{ reason, at: when }`: each field binds its own name, or what comes after `:`.
    field_patterns: $ => seq('{', repeat(seq($.field_pattern, optional(','))), '}'),

    field_pattern: $ => seq(
      field('name', fieldName($)),
      optional(seq(':', choice(prec(1, nameAs($, 'binding')), field('pattern', $.pattern)))),
    ),

    // `loop { ... }` or `loop (let i where Range(0, 99)) { ... }`
    loop_expression: $ => seq('loop', optional(field('counter', $.loop_counter)), field('body', $.block)),

    loop_counter: $ => seq('(', 'let', field('name', $._name), field('constraints', $.where_clause), ')'),

    break_expression: _ => 'break',

    // `spawn answer(request)`: starts an operation as a task of its own.
    spawn_expression: $ => prec.right(seq('spawn', field('call', $._expression))),

    // `native text_tile(column, row, tile)`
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

    // A name. `error` is a name too, outside its declarations.
    // `from` is a keyword only after `import { ... }` and `calls { ... }`;
    // elsewhere, such as a parameter called `from`, it's a name.
    _name: $ => choice(
      $.identifier,
      alias('error', $.identifier),
      alias('from', $.identifier),
      alias('channel', $.identifier),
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
 * A name, `error` included, shown as the node `kind`.
 *
 * @param {GrammarSymbols<string>} $
 * @param {string} kind
 */
function nameAs($, kind) {
  return choice(
    alias($.identifier, $[kind]),
    alias('error', $[kind]),
  );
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
