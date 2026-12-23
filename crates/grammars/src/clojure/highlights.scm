(sym_lit) @variable

(num_lit) @number

[
  (char_lit)
  (str_lit)
] @string

(regex_lit) @string.regex

[
  (bool_lit)
  (nil_lit)
] @constant.builtin

(kwd_lit) @constant

(list_lit
  .
  (sym_lit) @function)

((list_lit
  .
  (sym_lit) @keyword
  .
  (sym_lit) @function)
  (#match? @keyword "^(defn-?|defmacro|defmulti|defmethod|defprotocol|deftest|definline)$"))

((list_lit
  .
  (sym_lit) @keyword)
  (#match? @keyword "^(\\.\\.|->>?|and|as->|case|catch|comment|cond(->>?|p)?|declare|def[a-z]*-?|do|doall|dorun|doseq|dosync|dotimes|doto|finally|fn\\*?|for|if(-let|-not|-some)?|import|in-ns|lazy-seq|let(fn)?|locking|loop|monitor-enter|monitor-exit|new|ns|or|quote|recur|reify|require|set!|some->>?|throw|try|use|var|when(-first|-let|-not|-some)?|while|with-open|with-redefs|binding)$"))

(comment) @comment

(dis_expr) @comment

[
  "'"
  "`"
  "~"
  "@"
  "~@"
] @operator

[
  "("
  ")"
  "["
  "]"
  "{"
  "}"
] @punctuation.bracket
