(function_declaration
  body: (_ "{" (_)* @function.inside "}")) @function.around
(function_declaration) @function.around
(signature_declaration) @function.around
(constraint_declaration) @function.around
; A declaration's decorators belong to it.
(decorated_declaration
  declaration: [
    (function_declaration)
    (signature_declaration)
    (constraint_declaration)
  ]) @function.around

[
  (struct_declaration)
  (enum_declaration)
  (error_declaration)
] @class.around
(decorated_declaration
  declaration: [
    (struct_declaration)
    (enum_declaration)
    (error_declaration)
  ]) @class.around

(comment)+ @comment.around
