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

[
  "as"
  "key"
  "html"
  "snippet"
  "render"
  "const"
  "if"
  "else"
  "then"
  "each"
  "await"
  "catch"
  "debug"
] @keyword

[
  "{"
  "}"
] @punctuation.bracket

[
  "#"
  ":"
  "/"
  "@"
] @punctuation.special
