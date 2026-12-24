(tag_name) @tag

(comment) @comment

(attribute_name) @attribute

(quoted_attribute_value) @string

[
  "<"
  ">"
  "</"
  "/>"
] @punctuation.bracket

"=" @operator

(interpolation
  [
    "{{"
    "}}"
  ] @punctuation.special)

(directive_name) @attribute

(dynamic_directive_inner_value) @variable

[
  (directive_value)
  (directive_modifier)
] @function

(directive_attribute
  (quoted_attribute_value
    "\"" @punctuation.special))

(directive_attribute
  [
    ":"
    "."
    "@"
    "#"
  ] @punctuation.special)
