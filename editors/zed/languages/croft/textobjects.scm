(function_declaration
  body: (_ "{" (_)* @function.inside "}")) @function.around
(function_declaration) @function.around
(constraint_declaration) @function.around
; A declaration's decorators belong to it.
(decorated_declaration
  declaration: [(function_declaration) (constraint_declaration)]) @function.around

[
  (value_declaration)
  (enum_declaration)
  (service_declaration)
  (port_declaration)
  (adapter_declaration)
] @class.around
(decorated_declaration
  declaration: [
    (value_declaration)
    (enum_declaration)
    (service_declaration)
    (port_declaration)
    (adapter_declaration)
  ]) @class.around

(comment)+ @comment.around
