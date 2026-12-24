use super::*;

macro_rules! valid_remote_cases {
    ($($name:ident: $input:expr => ($scheme:expr, $host:expr, $path:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let parsed = $input.parse::<RemoteUrl>().expect("expected valid remote URL");
                assert_eq!(parsed.scheme(), $scheme);
                assert_eq!(parsed.host_str(), $host);
                assert_eq!(parsed.path(), $path);
            }
        )*
    };
}

valid_remote_cases! {
    remote_https_simple: "https://github.com/owner/repo.git" => ("https", Some("github.com"), "/owner/repo.git"),
    remote_scp_without_username: "github.com:owner/repo.git" => ("ssh", Some("github.com"), "/owner/repo.git"),
    remote_https_with_username: "https://user@github.com/owner/repo.git" => ("https", Some("github.com"), "/owner/repo.git"),
    remote_http_simple: "http://git.example.com/team/repo" => ("http", Some("git.example.com"), "/team/repo"),
    remote_ssh_scheme: "ssh://git@github.com/owner/repo.git" => ("ssh", Some("github.com"), "/owner/repo.git"),
    remote_git_scheme: "git://git.example.com/team/repo.git" => ("git", Some("git.example.com"), "/team/repo.git"),
    remote_file_scheme: "file:///path/to/repo" => ("file", None, "/path/to/repo"),
    remote_ssh_port: "ssh://git@github.com:2222/owner/repo.git" => ("ssh", Some("github.com"), "/owner/repo.git"),
    remote_https_port: "https://git.example.com:8443/team/repo" => ("https", Some("git.example.com"), "/team/repo"),
    remote_https_trailing_slash: "https://github.com/owner/repo/" => ("https", Some("github.com"), "/owner/repo/"),
    remote_https_query_and_fragment: "https://github.com/owner/repo.git?ref=main#readme" => ("https", Some("github.com"), "/owner/repo.git"),
    remote_ssh_tilde_path: "ssh://git@git.sr.ht/~user/repo" => ("ssh", Some("git.sr.ht"), "/~user/repo"),
    remote_scp_git: "git@github.com:owner/repo.git" => ("ssh", Some("github.com"), "/owner/repo.git"),
    remote_scp_org_username: "org-000000@github.com:owner/repo.git" => ("ssh", Some("github.com"), "/owner/repo.git"),
    remote_scp_dotted_username: "first.last@gitlab.example.com:group/repo.git" => ("ssh", Some("gitlab.example.com"), "/group/repo.git"),
    remote_scp_plus_username: "user+tag@git.example.com:team/repo.git" => ("ssh", Some("git.example.com"), "/team/repo.git"),
    remote_scp_underscore_username: "user_name@git.example.com:team/repo.git" => ("ssh", Some("git.example.com"), "/team/repo.git"),
    remote_scp_single_char_username: "a@git.example.com:x" => ("ssh", Some("git.example.com"), "/x"),
    remote_scp_uppercase_username: "First.Last@git.example.com:team/repo.git" => ("ssh", Some("git.example.com"), "/team/repo.git"),
    remote_scp_colon_in_path: "git@host:foo:bar/baz" => ("ssh", Some("host"), "/foo:bar/baz"),
    remote_https_uppercase_scheme: "HTTPS://github.com/owner/repo.git" => ("https", Some("github.com"), "/owner/repo.git"),
    remote_https_nested_path: "https://git.example.com/a/b/c/repo.git" => ("https", Some("git.example.com"), "/a/b/c/repo.git"),
    remote_ssh_nested_path: "ssh://git@git.example.com/group/sub/repo.git" => ("ssh", Some("git.example.com"), "/group/sub/repo.git"),
}

#[test]
fn remote_url_scp_expands_to_ssh_with_username() {
    let parsed = "git@github.com:owner/repo.git"
        .parse::<RemoteUrl>()
        .unwrap();
    assert_eq!(parsed.username(), "git");
    assert_eq!(parsed.port(), None);
}

#[test]
fn remote_url_https_preserves_userinfo() {
    let parsed = "https://user:pass@github.com/owner/repo.git"
        .parse::<RemoteUrl>()
        .unwrap();
    assert_eq!(parsed.username(), "user");
    assert_eq!(parsed.password(), Some("pass"));
}

#[test]
fn remote_url_preserves_query_and_fragment() {
    let parsed = "https://github.com/owner/repo.git?ref=main#readme"
        .parse::<RemoteUrl>()
        .unwrap();
    assert_eq!(parsed.query(), Some("ref=main"));
    assert_eq!(parsed.fragment(), Some("readme"));
}

#[test]
fn remote_url_reports_non_default_port() {
    let parsed = "ssh://git@github.com:2222/owner/repo.git"
        .parse::<RemoteUrl>()
        .unwrap();
    assert_eq!(parsed.port(), Some(2222));
}

#[test]
fn remote_url_scp_path_keeps_dot_git_suffix() {
    let parsed = "git@github.com:owner/repo.git"
        .parse::<RemoteUrl>()
        .unwrap();
    assert_eq!(parsed.path(), "/owner/repo.git");
    assert!(parsed.path().ends_with(".git"));
}

#[test]
fn remote_url_scp_with_colon_path_does_not_add_port() {
    let parsed = "git@host:foo:bar/baz".parse::<RemoteUrl>().unwrap();
    assert_eq!(parsed.port(), None);
    assert_eq!(parsed.username(), "git");
}

#[test]
fn remote_url_equality_compares_normalized_url() {
    let left = "HTTPS://GitHub.COM/owner/repo.git"
        .parse::<RemoteUrl>()
        .unwrap();
    let right = "https://github.com/owner/repo.git"
        .parse::<RemoteUrl>()
        .unwrap();
    assert_eq!(left, right);
}

#[test]
fn remote_url_clone_is_equal() {
    let parsed = "git@github.com:owner/repo.git"
        .parse::<RemoteUrl>()
        .unwrap();
    assert_eq!(parsed.clone(), parsed);
}

macro_rules! invalid_remote_cases {
    ($($name:ident: $input:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert!(
                    $input.parse::<RemoteUrl>().is_err(),
                    "expected {:?} to fail",
                    $input
                );
            }
        )*
    };
}

invalid_remote_cases! {
    remote_rejects_empty: "",
    remote_rejects_plain_word: "not_a_url",
    remote_rejects_relative_path: "owner/repo.git",
    remote_rejects_http_scheme_only: "http://",
    remote_rejects_https_scheme_only: "https://",
    remote_rejects_leading_colons: "://github.com/owner/repo.git",
    remote_rejects_at_only: "@github.com:owner/repo.git",
    remote_rejects_unclosed_ipv6: "http://[::1/owner/repo",
    remote_rejects_space_only: "   ",
    remote_rejects_colon_only: ":",
    remote_rejects_backslash_only: "\\\\",
}
