/**
 * @file Tree-sitter grammar for the Croft domain language.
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
  issue: 13,
  postfix: 14,
};

// crates/croft_syntax/src/keyword.rs. A field name after `.` or in a record can
// be any of these: `score.value`, `Score { value: 3 }`.
const KEYWORDS = [
  'context', 'domain', 'export', 'import', 'value', 'entity', 'aggregate',
  'identity', 'enum', 'const', 'constraint', 'signature', 'invariant', 'error', 'event',
  'command', 'factory', 'policy', 'fn', 'service', 'port', 'adapter', 'repository',
  'translation', 'let', 'set', 'loop', 'break', 'spawn', 'emit', 'issue', 'if',
  'match', 'with', 'where', 'each', 'calls', 'native', 'or', 'true', 'false',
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
    // `calls { Screen }` then `from != to` on the next line: the context the
    // ports come from, or a contract line about a parameter called `from`.
    [$.calls_clause],
    // `Err(other` in a pattern: a binding, or a pattern of its own.
    [$.pattern, $._name],
  ],

  rules: {
    source_file: $ => repeat(choice($.domain_declaration, $.context_declaration)),

    // `// ...` to the end of the line, or `/* ... */`, which ends at the first
    // `*/` as in C, so block comments don't nest.
    comment: _ => token(choice(
      seq('//', /[^\n]*/),
      seq('/*', /[^*]*\*+([^/*][^*]*\*+)*/, '/'),
    )),

    // Files and contexts.

    // `context Dungeon { ... }`, or `context Dungeon` as a header line that
    // claims the rest of the file. A header line can be followed by an
    // `aggregate`, `service` or `adapter` header line.
    context_declaration: $ => choice(
      seq('context', field('name', $._type_name), field('body', $.declaration_list)),
      prec.right(seq(
        'context',
        field('name', $._type_name),
        repeat(seq($._context_item, optional(','))),
        optional(choice(
          alias($._aggregate_header, $.aggregate_declaration),
          alias($._service_header, $.service_declaration),
          alias($._adapter_header, $.adapter_declaration),
        )),
      )),
    ),

    declaration_list: $ => seq('{', repeat(seq($._context_item, optional(','))), '}'),

    _context_item: $ => choice(
      $.export_declaration,
      $.import_declaration,
      $.value_declaration,
      $.enum_declaration,
      $.error_declaration,
      $.const_declaration,
      $.identity_declaration,
      $.constraint_declaration,
      $.aggregate_declaration,
      $.function_declaration,
      $.service_declaration,
      $.policy_declaration,
      $.port_declaration,
      $.adapter_declaration,
      $.repository_declaration,
      $.channel_declaration,
    ),

    export_declaration: $ => seq('export', $.path_list),

    // `import { EnemyId, Room.EnemyDefeated } from Dungeon`
    import_declaration: $ => seq('import', $.import_list, 'from', field('from', $.path)),

    // `{ Keyboard, Screen as screen }`: the names an `import` or `calls` brings in.
    import_list: $ => seq('{', repeat(seq($.imported_name, optional(','))), '}'),

    imported_name: $ => seq($.path, optional(seq('as', field('alias', $.identifier)))),

    path_list: $ => seq('{', repeat(seq($.path, optional(','))), '}'),

    path: $ => prec.right(seq($._name, repeat(seq('.', $._name)))),

    // `domain Game { contexts { ... }, import { ... } from X, calls { Screen } } = { ... }`
    domain_declaration: $ => prec.right(seq(
      'domain',
      field('name', $._type_name),
      '{',
      repeat(seq(choice($.context_map, $.import_declaration, $.calls_clause), optional(','))),
      '}',
      '=',
      field('body', $._expression),
    )),

    // `contexts { Scoring uses Dungeon, Platform uses Dungeon }`, or one context on its own: `contexts { Shop }`
    context_map: $ => seq('contexts', '{', repeat(seq($.context_relation, optional(','))), '}'),

    // `Scoring uses Dungeon`: the downstream context first, then the one it uses.
    context_relation: $ => seq(
      field('downstream', $._context_name),
      optional(seq('uses', field('upstream', $._context_name))),
    ),

    // A context in the map: `Dungeon`, or a package's, `Money.Pricing`.
    _context_name: $ => seq(typeName($), repeat(seq('.', typeName($)))),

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

    entity_declaration: $ => seq('entity', field('name', $._type_name), field('body', $.record_body)),

    // Fields and invariants, separated by commas or new lines.
    record_body: $ => seq('{', repeat(seq(choice($.field_declaration, $.invariant), optional(','))), '}'),

    // `id: RoomId` or `hit_points: Int where Range(0, 100)`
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

    // `Coins(count: Int where Range(1, 99))` or `None`
    enum_variant: $ => seq(
      field('name', $.identifier),
      optional(seq('(', repeat(seq($.field_declaration, optional(','))), ')')),
    ),

    error_declaration: $ => seq('error', field('name', $._type_name), optional(field('fields', $.field_list))),

    event_declaration: $ => seq('event', field('name', $._type_name), optional(field('fields', $.field_list))),

    const_declaration: $ => prec.right(seq(
      'const',
      field('name', $.identifier),
      ':',
      field('type', $.type),
      optional(field('constraints', $.where_clause)),
      '=',
      field('value', $._expression),
    )),

    // `identity RoomId for Room: Int where Range(1, 20)`
    identity_declaration: $ => seq(
      'identity',
      field('name', $._type_name),
      'for',
      field('owner', $.path),
      ':',
      field('type', $.type),
      optional(field('constraints', $.where_clause)),
    ),

    // Aggregates.

    aggregate_declaration: $ => seq(
      'aggregate',
      field('name', $._type_name),
      '{',
      repeat(seq($._aggregate_member, optional(','))),
      '}',
    ),

    // `aggregate Room` after a context header: the rest of the file is its members.
    _aggregate_header: $ => prec.right(seq('aggregate', field('name', $._type_name), repeat(seq($._aggregate_member, optional(','))))),

    _aggregate_member: $ => choice(
      $.entity_declaration,
      $.invariant,
      $.error_declaration,
      $.event_declaration,
      $.function_declaration,
      $.field_declaration,
    ),

    // `invariant ExitClear or ExitBlocked`
    invariant: $ => prec.right(seq(
      'invariant',
      field('constraint', $.constraint_use),
      optional(seq('or', field('error', $._expression))),
    )),

    // Constraints.

    // `where Length(0, MAX_ENEMIES), each Alive`
    where_clause: $ => seq(
      'where',
      $.constraint_use,
      optional($.constraint_error),
      repeat(seq(',', $.constraint_use, optional($.constraint_error))),
    ),

    // `Range(1, 20)`, `Alive` or `each Alive`
    constraint_use: $ => prec.right(seq(
      optional('each'),
      field('name', $.path),
      optional(field('arguments', $.arguments)),
    )),

    // On a parameter, the error a broken constraint fails the call with:
    // the `or Overdosed` in `where Overdose(4000) or Overdosed`.
    constraint_error: $ => prec.right(seq('or', field('error', $._expression))),

    // `constraint Alive(enemy: Room.Enemy) = enemy.hit_points > 0`
    constraint_declaration: $ => prec.right(seq(
      'constraint',
      field('name', $.identifier),
      field('parameters', $.parameters),
      '=',
      field('body', $._expression),
    )),

    // Functions and behaviour.

    // `service Movement { export { take }  calls { Rooms }  fn take(...) = ... }`:
    // its operations, the ones other services may call, and its `calls` for
    // operations that list none. `croft fmt` puts `export` and `calls` first.
    service_declaration: $ => seq(
      'service',
      field('name', $._type_name),
      '{',
      repeat(seq($._service_member, optional(','))),
      '}',
    ),

    // `service Movement` after a context header: the rest of the file is its operations.
    _service_header: $ => prec.right(seq(
      'service',
      field('name', $._type_name),
      repeat(seq($._service_member, optional(','))),
    )),

    // What a service holds, in any order.
    _service_member: $ => choice(
      $.export_declaration,
      $.calls_clause,
      $.function_declaration,
    ),

    // Anything with a signature. Only the name is required.
    function_declaration: $ => $._signature,

    _signature: $ => prec.right(seq(
      field('kind', choice('fn', 'translation', 'command', 'factory', 'signature')),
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

    // `(enemy_id: EnemyId, damage: Int where Range(1, 20))`. In an adapter,
    // types can be left out: `fn draw(sprite, at) = ...`.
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

    // `calls { Keyboard as keyboard } from Dungeon`, or without `from` for a port already in scope.
    calls_clause: $ => seq(
      'calls',
      $.import_list,
      optional(seq('from', field('from', $.path))),
    ),

    // `policy DropLoot when Room.EnemyDefeated = { ... }`
    policy_declaration: $ => seq(
      'policy',
      field('name', $._type_name),
      'when',
      field('event', $.path),
      '=',
      field('body', $._expression),
    ),

    // Ports, adapters and repositories.

    port_declaration: $ => seq('port', field('name', $._type_name), '{', repeat(seq($.function_declaration, optional(','))), '}'),

    // `adapter SpectrumScreen for Screen { ... }`
    adapter_declaration: $ => seq(
      'adapter',
      field('name', $._type_name),
      'for',
      field('port', $.path),
      '{',
      repeat(seq(choice($.function_declaration, $.field_declaration), optional(','))),
      '}',
    ),

    // `adapter FixedClock for Clock` after a context header line: the rest of the
    // file is its fields and operations.
    _adapter_header: $ => prec.right(seq(
      'adapter',
      field('name', $._type_name),
      'for',
      field('port', $.path),
      repeat(seq(choice($.function_declaration, $.field_declaration), optional(','))),
    )),

    // `repository Rooms for Room`, or with the operations it gives:
    // `repository Rooms for Room { fn find(id: RoomId): ... }`
    repository_declaration: $ => seq(
      'repository',
      field('name', $._type_name),
      'for',
      field('aggregate', $.path),
      optional(seq('{', repeat($.function_declaration), '}')),
    ),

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

    // `Int`, `Room.Error`, `List<Enemy>`, `Result<Unit, GameError>`, `String<32>`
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
      $.issue_expression,
      $.emit_expression,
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

    // `enemy with { hit_points: remaining }`
    with_expression: $ => prec(PREC.postfix, seq(
      field('value', $._expression),
      'with',
      field('fields', $.field_values),
    )),

    // `Position { x: 0, y: 0 }` or `Room.Enemy { ... }`
    record_expression: $ => prec.dynamic(1, seq(
      field('name', choice($._name, $.field_expression)),
      field('fields', $.field_values),
    )),

    // `(start, amount: 100)`
    arguments: $ => seq('(', optional(seq(
      $._argument,
      repeat(seq(',', $._argument)),
      optional(','),
    )), ')'),

    _argument: $ => choice($.named_argument, $._expression),

    named_argument: $ => prec.right(seq(field('name', $._name), ':', field('value', $._expression))),

    // `{ x: 10, y: 20 }`, or `{ enemy_id }` for `{ enemy_id: enemy_id }`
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

    // `match kind { Coins(count) -> count * 10 }`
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

    // `issue Attack(enemy_id: target, damage: 5) on room`. A `?` after the
    // target applies to the issue.
    issue_expression: $ => prec(PREC.issue, seq(
      'issue',
      field('command', $._name),
      optional(field('arguments', $.arguments)),
      'on',
      field('target', $._expression),
    )),

    // `emit EnemyDamaged { enemy_id, remaining }`
    emit_expression: $ => prec.right(seq(
      'emit',
      field('event', $.path),
      optional(field('fields', $.field_values)),
    )),

    // `native zx_print_at(at.y / 8, at.x / 8, text)`
    native_call: $ => seq('native', field('function', $.identifier), field('arguments', $.arguments)),

    // `enemy -> enemy.hit_points > 0`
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

    // A name. `event` and `error` are names too, outside their declarations.
    // `from` is a keyword only after `import { ... }` and `calls { ... }`;
    // elsewhere, such as a parameter called `from`, it's a name.
    _name: $ => choice(
      $.identifier,
      alias('event', $.identifier),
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
 * A name, `event` and `error` included, shown as the node `kind`.
 *
 * @param {GrammarSymbols<string>} $
 * @param {string} kind
 */
function nameAs($, kind) {
  return choice(
    alias($.identifier, $[kind]),
    alias('event', $[kind]),
    alias('error', $[kind]),
  );
}

/**
 * A name in a type position: `Room.Error`, `List`.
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
