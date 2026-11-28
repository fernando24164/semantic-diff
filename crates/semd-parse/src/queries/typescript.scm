; TypeScript items. `const f = () => …` captures the lexical declaration as
; the span and the declarator as the semantic node.

(function_declaration
  name: (identifier) @name) @item

(class_declaration
  name: (type_identifier) @name) @item

(method_definition
  name: (property_identifier) @name) @item

(interface_declaration
  name: (type_identifier) @name) @item

(lexical_declaration
  (variable_declarator
    name: (identifier) @name
    value: [(arrow_function) (function_expression)]) @decl) @item
