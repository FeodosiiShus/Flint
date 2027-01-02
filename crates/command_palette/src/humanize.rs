pub fn humanize_action_name(name: &str) -> String {
    let chars = name.chars().collect::<Vec<_>>();
    let capacity = name.len() + chars.iter().filter(|c| c.is_uppercase()).count();
    let mut result = String::with_capacity(capacity);
    let mut index = 0;

    while let Some(&char) = chars.get(index) {
        if char == ':' {
            append_colon(&mut result);
            index += 1;
        } else if char == '_' {
            result.push(' ');
            index += 1;
        } else if char.is_uppercase() {
            index = append_uppercase_run(&mut result, &chars, index);
        } else {
            result.push(char);
            index += 1;
        }
    }

    result
}

fn append_colon(result: &mut String) {
    if result.ends_with(':') {
        result.push(' ');
    } else {
        result.push(':');
    }
}

fn push_space_if_needed(result: &mut String) {
    if !result.ends_with(' ') {
        result.push(' ');
    }
}

fn push_spaced_lowercase(result: &mut String, char: char) {
    push_space_if_needed(result);
    result.extend(char.to_lowercase());
}

fn append_uppercase_run(result: &mut String, chars: &[char], start: usize) -> usize {
    let mut end = start + 1;
    while chars.get(end).is_some_and(|next| next.is_uppercase()) {
        end += 1;
    }

    let Some(run) = chars.get(start..end) else {
        return end;
    };
    let split_before_last = chars.get(end).is_some_and(|next| next.is_lowercase());
    let Some((&last, prefix)) = run.split_last() else {
        return end;
    };

    if prefix.is_empty() {
        push_spaced_lowercase(result, last);
    } else if split_before_last {
        push_space_if_needed(result);
        result.extend(prefix);
        push_spaced_lowercase(result, last);
    } else {
        push_space_if_needed(result);
        result.extend(run);
    }
    end
}

#[cfg(test)]
mod tests {
    use super::humanize_action_name;

    #[test]
    fn test_humanize_action_name() {
        assert_eq!(
            humanize_action_name("editor::GoToDefinition"),
            "editor: go to definition"
        );
        assert_eq!(
            humanize_action_name("editor::Backspace"),
            "editor: backspace"
        );
        assert_eq!(
            humanize_action_name("go_to_line::Deploy"),
            "go to line: deploy"
        );
        assert_eq!(humanize_action_name("editor::OpenURL"), "editor: open URL");
        assert_eq!(
            humanize_action_name("editor::OpenURLParser"),
            "editor: open URL parser"
        );
        assert_eq!(
            humanize_action_name("редактор::Открыть😀"),
            "редактор: открыть😀"
        );
        assert_eq!(
            humanize_action_name("editor::ОткрытьURL😀"),
            "editor: открыть URL😀"
        );
    }
}
