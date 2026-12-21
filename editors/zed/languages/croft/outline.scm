; The outline panel and symbol search: the module a file belongs to, its
; declarations, its module state, and the fields of its values.

(module_header "module" @context name: (_) @name) @item
(value_declaration "value" @context name: (_) @name) @item
(enum_declaration "enum" @context name: (_) @name) @item
(enum_variant name: (_) @name) @item
(error_declaration "error" @context name: (_) @name) @item
(const_declaration "const" @context name: (_) @name) @item
(constraint_declaration "constraint" @context name: (_) @name) @item
(function_declaration "fn" @context name: (_) @name) @item
(channel_declaration "channel" @context name: (_) @name) @item
(let_declaration "let" @context "mut" @context name: (_) @name) @item
(value_declaration (record_body (field_declaration name: (_) @name) @item))
