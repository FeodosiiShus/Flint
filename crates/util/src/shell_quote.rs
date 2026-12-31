//! Quotes arguments for PowerShell, pwsh and cmd.

use std::borrow::Cow;

fn quote_windows(arg: &str, enclose: bool) -> Cow<'_, str> {
    if arg.is_empty() {
        return Cow::Borrowed("\"\"");
    }

    let needs_quoting = arg.chars().any(|c| c == ' ' || c == '\t' || c == '"');
    if !needs_quoting {
        return Cow::Borrowed(arg);
    }

    let mut result = String::with_capacity(arg.len() + 2);

    if enclose {
        result.push('"');
    }

    let mut chars = arg.chars().peekable();

    while let Some(current) = chars.next() {
        if current == '\\' {
            let mut num_backslashes = 1;
            while chars.peek() == Some(&'\\') {
                chars.next();
                num_backslashes += 1;
            }

            if chars.peek() == Some(&'"') {
                // Backslashes followed by quote: double the backslashes and escape the quote
                for _ in 0..(num_backslashes * 2 + 1) {
                    result.push('\\');
                }
                result.push('"');
                chars.next();
            } else if chars.peek().is_none() {
                // Trailing backslashes: double them (they precede the closing quote)
                for _ in 0..(num_backslashes * 2) {
                    result.push('\\');
                }
            } else {
                // Backslashes not followed by quote: output as-is
                for _ in 0..num_backslashes {
                    result.push('\\');
                }
            }
        } else if current == '"' {
            // Quote not preceded by backslash: escape it
            result.push('\\');
            result.push('"');
        } else {
            result.push(current);
        }
    }

    if enclose {
        result.push('"');
    }
    Cow::Owned(result)
}

fn needs_quoting_powershell(s: &str) -> bool {
    s.is_empty()
        || s.chars().any(|c| {
            c.is_whitespace()
                || matches!(
                    c,
                    '"' | '`'
                        | '$'
                        | '&'
                        | '|'
                        | '<'
                        | '>'
                        | ';'
                        | '('
                        | ')'
                        | '['
                        | ']'
                        | '{'
                        | '}'
                        | ','
                        | '\''
                        | '@'
                )
        })
}

fn need_quotes_powershell(arg: &str) -> bool {
    let mut quote_count = 0;
    for c in arg.chars() {
        if c == '"' {
            quote_count += 1;
        } else if c.is_whitespace() && (quote_count % 2 == 0) {
            return true;
        }
    }
    false
}

fn escape_powershell_quotes(s: &str) -> String {
    let mut result = String::with_capacity(s.len() + 4);
    result.push('\'');
    for c in s.chars() {
        if c == '\'' {
            result.push('\'');
        }
        result.push(c);
    }
    result.push('\'');
    result
}

pub fn quote_powershell(arg: &str) -> Cow<'_, str> {
    let ps_will_quote = need_quotes_powershell(arg);
    let crt_quoted = quote_windows(arg, !ps_will_quote);

    if !needs_quoting_powershell(arg) {
        return crt_quoted;
    }

    Cow::Owned(escape_powershell_quotes(&crt_quoted))
}

pub fn quote_pwsh(arg: &str) -> Cow<'_, str> {
    if arg.is_empty() {
        return Cow::Borrowed("''");
    }

    if !needs_quoting_powershell(arg) {
        return Cow::Borrowed(arg);
    }

    Cow::Owned(escape_powershell_quotes(arg))
}

pub fn quote_cmd(arg: &str) -> Cow<'_, str> {
    let crt_quoted = quote_windows(arg, true);

    let needs_cmd_escaping = crt_quoted.contains(['"', '%', '^', '<', '>', '&', '|', '(', ')']);

    if !needs_cmd_escaping {
        return crt_quoted;
    }

    let mut result = String::with_capacity(crt_quoted.len() * 2);
    for c in crt_quoted.chars() {
        match c {
            '^' | '"' | '<' | '>' | '&' | '|' | '(' | ')' => {
                result.push('^');
                result.push(c);
            }
            '%' => {
                result.push_str("%%cd:~,%");
            }
            _ => result.push(c),
        }
    }
    Cow::Owned(result)
}
