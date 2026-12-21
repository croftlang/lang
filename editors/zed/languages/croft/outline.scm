; The outline panel and symbol search: the module a file belongs to, its
; declarations, and what is inside them.

(module_header "module" @context name: (_) @name) @item
(value_declaration "value" @context name: (_) @name) @item
(enum_declaration "enum" @context name: (_) @name) @item
(enum_variant name: (_) @name) @item
(error_declaration "error" @context name: (_) @name) @item
(const_declaration "const" @context name: (_) @name) @item
(constraint_declaration "constraint" @context name: (_) @name) @item
(service_declaration "service" @context name: (_) @name) @item
(function_declaration kind: _ @context name: (_) @name) @item
(port_declaration "port" @context name: (_) @name) @item
(adapter_declaration "adapter" @context name: (_) @name "for" @context port: (_) @context) @item
(value_declaration (record_body (field_declaration name: (_) @name) @item))
(adapter_declaration (field_declaration name: (_) @name) @item)
