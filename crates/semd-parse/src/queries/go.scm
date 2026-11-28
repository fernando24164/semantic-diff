; Go items. Methods carry their receiver type in the qualified name; type
; declarations are Struct/Interface/TypeAlias depending on the `type` field.

(function_declaration
  name: (identifier) @name) @item

(method_declaration
  receiver: (parameter_list
    (parameter_declaration
      type: [
        (type_identifier) @owner
        (pointer_type (type_identifier) @owner)
      ]))
  name: (field_identifier) @name) @item

(type_declaration
  (type_spec name: (type_identifier) @name) @decl) @item

(type_declaration
  (type_alias name: (type_identifier) @name) @decl) @item
