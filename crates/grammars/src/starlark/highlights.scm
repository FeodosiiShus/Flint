(attribute
  attribute: (identifier) @property)

(comment) @comment

(string) @string

(integer) @number
(float) @number

(true) @constant.builtin
(false) @constant.builtin
(none) @constant.builtin

(function_definition
  name: (identifier) @function.definition)

(call
  function: (primary_expression
    (identifier) @function.call))

(call
  function: (primary_expression
    (attribute
      attribute: (identifier) @function.call)))

(parameters
  (parameter
    (identifier) @variable.parameter))

(default_parameter
  name: (identifier) @variable.parameter)

(lambda_parameters
  (parameter
    (identifier) @variable.parameter))

(keyword_argument
  name: (identifier) @variable.parameter)

(load_statement) @keyword.import
(aliased_load
  (identifier) @variable)

[
  "def"
  "lambda"
] @keyword.function

[
  "if"
  "elif"
  "else"
] @keyword.conditional

[
  "for"
  "in"
] @keyword.repeat

[
  "return"
  "load"
] @keyword

[
  "and"
  "or"
  "not"
] @keyword.operator

[
  "+"
  "-"
  "*"
  "**"
  "/"
  "//"
  "%"
  "|"
  "&"
  "^"
  "~"
  "<"
  ">"
  "<="
  ">="
  "=="
  "!="
  "="
  "+="
  "-="
  "*="
  "/="
  "//="
  "%="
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
  ","
  "."
  ":"
] @punctuation.delimiter

(identifier) @variable
