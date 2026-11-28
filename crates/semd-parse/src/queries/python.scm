; Python items. Decorated definitions capture the outer node as the span so
; decorators are part of the symbol; `@decl` is the inner definition.

(function_definition
  name: (identifier) @name) @item

(class_definition
  name: (identifier) @name) @item

(decorated_definition
  definition: (function_definition name: (identifier) @name) @decl) @item

(decorated_definition
  definition: (class_definition name: (identifier) @name) @decl) @item
