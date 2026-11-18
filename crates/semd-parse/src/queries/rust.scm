; Rust items (tree-sitter-rust, pinned in semd-parse/Cargo.toml).
;
; One `@item` pattern per covered kind. `@name` where the grammar names the
; declarator, `@params` for function signatures, `@owner` for the impl
; target type. Body regions, visibility, docs and qualified names are
; resolved in langs/rust.rs from fields and ancestry (methods, trait
; members and mod members match the same patterns; nesting inside function
; bodies is skipped in code).

(function_item
  name: (_) @name
  parameters: (_) @params) @item

; Declarations without bodies (trait methods, prototypes).
(function_signature_item
  name: (_) @name
  parameters: (_) @params) @item

(struct_item
  name: (_) @name) @item

(enum_item
  name: (_) @name) @item

(trait_item
  name: (_) @name) @item

(impl_item
  type: (_) @owner) @item

(mod_item
  name: (_) @name) @item

(const_item
  name: (_) @name) @item

(static_item
  name: (_) @name) @item

(type_item
  name: (_) @name) @item

(macro_definition
  name: (_) @name) @item
