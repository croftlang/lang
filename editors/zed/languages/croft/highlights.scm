; Highlights for Croft. Later patterns win, as in Zed and Neovim, so general
; captures come first and more specific ones after them.

; Names

(identifier) @variable

((identifier) @type
  (#match? @type "^[A-Z]"))

((identifier) @constant
  (#match? @constant "^[A-Z][A-Z0-9_]+$"))

((identifier) @variable.special
  (#eq? @variable.special "_"))

(type_identifier) @type

((type_identifier) @type.builtin
  (#match? @type.builtin "^(Int|Float|Decimal|Bool|String|Bytes|Unit|Next|List|Map|Set|Option|Result)$"))

(field_identifier) @property

(field_declaration name: (identifier) @property)
(named_argument name: (identifier) @property)

(parameter name: (identifier) @variable.parameter)
(parameter_constraint name: (identifier) @variable.parameter)
(lambda_expression parameter: (identifier) @variable.parameter)
(binding) @variable.parameter

; Declarations

(function_declaration name: (identifier) @function)
(constraint_declaration name: (identifier) @function)
(policy_declaration name: (type_identifier) @function)
(const_declaration name: (identifier) @constant)
(enum_variant name: (identifier) @constructor)

; Calls, constraints and patterns

(call_expression function: (identifier) @function)
(call_expression function: (field_expression field: (field_identifier) @function))
(native_call function: (identifier) @function)
(issue_expression command: (identifier) @function)

((identifier) @constructor
  (#match? @constructor "^(Some|None|Ok|Err)$"))

(record_expression name: (identifier) @type)
(record_expression name: (field_expression field: (field_identifier) @type))

; In a path, `Room` in `Room.Error` is a type; the last segment of a
; constraint or pattern is the constraint or variant itself.
((path (identifier) @type)
  (#match? @type "^[A-Z]"))
((path (identifier) @constant)
  (#match? @constant "^[A-Z][A-Z0-9_]+$"))
(constraint_use name: (path (identifier) @function .))
(pattern name: (path (identifier) @constructor .))
; A capitalised name in a pattern's brackets is a variant: `Err(NotFound)`.
((binding) @constructor
  (#match? @constructor "^[A-Z]"))

; Literals

(integer) @number
(float) @number
(boolean) @boolean
(string) @string
(escape_sequence) @string.escape
(comment) @comment

; Keywords

[
  "context"
  "domain"
  "export"
  "import"
  "from"
  "as"
  "value"
  "entity"
  "aggregate"
  "identity"
  "enum"
  "include"
  "const"
  "constraint"
  "signature"
  "invariant"
  "error"
  "event"
  "command"
  "factory"
  "policy"
  "when"
  "fn"
  "service"
  "translation"
  "port"
  "adapter"
  "repository"
  "channel"
  "for"
  "contexts"
  "uses"
  "calls"
  "let"
  "set"
  "loop"
  "spawn"
  "emit"
  "issue"
  "on"
  "if"
  "match"
  "with"
  "where"
  "each"
  "native"
  "or"
] @keyword

(break_expression) @keyword

; Operators and punctuation

[
  "||" "&&" "==" "!=" "<=" ">=" "<<" ">>"
  "+" "-" "*" "/" "%" "|" "^" "&" "!" "~"
  "=" "->" "?"
] @operator

(binary_expression operator: ["<" ">"] @operator)

["(" ")" "{" "}" "[" "]"] @punctuation.bracket

; `{name}` in a string is code: the braces stand out and the expression
; between them is highlighted like any other. Zed lets the later pattern
; win, so this comes after the brackets.
(interpolation) @embedded
(interpolation ["{" "}"] @punctuation.special)
(format_codes) @string.special

(type_arguments ["<" ">"] @punctuation.bracket)
(type_parameters ["<" ">"] @punctuation.bracket)

["," "." ":"] @punctuation.delimiter
; A value's `:` before its format codes, after the delimiters so it wins.
(interpolation ":" @punctuation.special)
