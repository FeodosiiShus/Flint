(identifier) @property

(comment) @comment

(string) @string
(string_interp) @string
(format) @string.special

(number) @number

(keyword) @keyword

[
  "if"
  "then"
  "else"
  "elif"
  "end"
  "as"
  "def"
  "reduce"
  "foreach"
  "try"
  "catch"
  "and"
  "or"
  "import"
  "include"
  "module"
  "label"
  "break"
] @keyword

(funcdef
  (identifier) @function.definition)

(funcname) @function.call

(variable) @variable

(objectkey) @property

(index) @punctuation.bracket

(recurse) @operator

(import_) @keyword.import
(moduleheader) @keyword.import

[
  "|"
  "+"
  "-"
  "*"
  "/"
  "%"
  "=="
  "!="
  "<"
  ">"
  "<="
  ">="
  "//"
  "="
  "|="
  "+="
  "-="
  "*="
  "/="
  "%="
  "//="
  "?"
  "."
] @operator

[
  "("
  ")"
  "["
  "]"
  "{"
  "}"
] @punctuation.bracket

[
  ":"
  ";"
  ","
] @punctuation.delimiter

[
  "null"
  "true"
  "false"
] @constant.builtin
