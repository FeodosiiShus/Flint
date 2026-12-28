pub(in crate::branch_operations) fn untracked_files_message(
    operation: &str,
    files: &[String],
) -> String {
    format!(
        "Move or commit them before {operation}\n{}",
        listed_files(files)
    )
}

pub(in crate::branch_operations) fn listed_files(files: &[String]) -> String {
    const MAX_LISTED_FILES: usize = 5;
    let mut listed = files
        .iter()
        .take(MAX_LISTED_FILES)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    if files.len() > MAX_LISTED_FILES {
        listed.push_str(&format!("\nand {} more", files.len() - MAX_LISTED_FILES));
    }
    listed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untracked_files_message_lists_at_most_five_files_on_their_own_lines() {
        let message =
            untracked_files_message("merge", &["a.txt".to_string(), "b/c.txt".to_string()]);
        assert_eq!(message, "Move or commit them before merge\na.txt\nb/c.txt");

        let many = (0..8)
            .map(|index| format!("f{index}.txt"))
            .collect::<Vec<_>>();
        assert_eq!(
            untracked_files_message("rebase", &many),
            "Move or commit them before rebase\nf0.txt\nf1.txt\nf2.txt\nf3.txt\nf4.txt\nand 3 more"
        );
    }
}
