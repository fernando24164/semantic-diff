; JavaScript items (same shape as TypeScript, with `identifier` class names).

(function_declaration
  name: (identifier) @name) @item

(class_declaration
  name: (identifier) @name) @item

(method_definition
  name: (property_identifier) @name) @item

(lexical_declaration
  (variable_declarator
    name: (identifier) @name
    value: [(arrow_function) (function_expression)]) @decl) @item
