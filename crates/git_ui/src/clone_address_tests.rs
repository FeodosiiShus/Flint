use super::clone_address_problem;

const NOT_AN_ADDRESS: &str = "This isn\u{2019}t the address of a repository.";

#[test]
fn a_local_path_may_contain_spaces() {
    assert!(clone_address_problem("/Users/me/My Repo").is_none());
    assert!(clone_address_problem("C:\\My Repo").is_none());
}

#[test]
fn a_remote_address_may_not_contain_spaces() {
    assert_eq!(
        clone_address_problem("https://example.com/My Repo"),
        Some(NOT_AN_ADDRESS)
    );
    assert_eq!(
        clone_address_problem("git@example.com:My Repo"),
        Some(NOT_AN_ADDRESS)
    );
}

#[test]
fn an_address_without_a_separator_is_still_refused() {
    assert_eq!(clone_address_problem("example"), Some(NOT_AN_ADDRESS));
}
