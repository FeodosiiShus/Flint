use super::get_host_from_git_remote_url;

macro_rules! host_valid_cases {
    ($($name:ident: $input:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(get_host_from_git_remote_url($input).unwrap(), $expected);
            }
        )*
    };
}

host_valid_cases! {
    host_scp_github: "git@github.com:zed-industries/zed.git" => "github.com",
    host_scp_azure_ssh: "git@ssh.dev.azure.com:v3/org/project/repo" => "ssh.dev.azure.com",
    host_scp_dotted_host: "git@my.super.long.subdomain.com:org/repo.git" => "my.super.long.subdomain.com",
    host_scp_hyphenated_host: "git@my-host.example.com:org/repo" => "my-host.example.com",
    host_scp_no_path: "git@host:repo" => "host",
    host_https_basic: "https://github.com/owner/repo.git" => "github.com",
    host_https_with_user: "https://user@github.com/owner/repo.git" => "github.com",
    host_https_with_credentials: "https://user:pass@git.example.com/owner/repo.git" => "git.example.com",
    host_http_basic: "http://git.example.com/owner/repo" => "git.example.com",
    host_https_with_port: "https://git.example.com:8443/owner/repo" => "git.example.com",
    host_ssh_scheme: "ssh://git@github.com/owner/repo.git" => "github.com",
    host_git_scheme: "git://git.example.com/owner/repo.git" => "git.example.com",
    host_https_uppercase_domain: "https://GitHub.COM/owner/repo.git" => "github.com",
    host_https_with_query: "https://git.example.com/owner/repo?x=1" => "git.example.com",
    host_https_with_fragment: "https://git.example.com/owner/repo#frag" => "git.example.com",
    host_https_nested_path: "https://git.example.com/group/sub/repo.git" => "git.example.com",
}

macro_rules! host_invalid_cases {
    ($($name:ident: $input:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert!(get_host_from_git_remote_url($input).is_err());
            }
        )*
    };
}

host_invalid_cases! {
    host_rejects_empty: "",
    host_rejects_relative_path: "owner/repo",
    host_rejects_file_url: "file:///tmp/repo",
    host_rejects_plain_word: "not a url",
    host_rejects_malformed_http: "http://",
    host_rejects_malformed_ssh: "ssh://",
    host_rejects_git_at_without_colon: "git@",
}

#[test]
fn host_error_mentions_missing_host() {
    let error = get_host_from_git_remote_url("file:///tmp/repo").unwrap_err();
    assert!(error.to_string().contains("URL has no host"));
}
