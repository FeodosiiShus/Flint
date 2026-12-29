use super::*;

#[test]
fn a_search_with_options_opens_the_project_search_view() {
    let plain = DeploySearch::default;
    let with_query = DeploySearch {
        query: Some("needle".to_string()),
        ..plain()
    };
    assert!(!needs_project_search_view(&plain()));
    assert!(!needs_project_search_view(&with_query));

    let cases = [
        DeploySearch {
            replace_enabled: true,
            ..plain()
        },
        DeploySearch {
            included_files: Some("*.rs".to_string()),
            ..plain()
        },
        DeploySearch {
            excluded_files: Some("target/**".to_string()),
            ..plain()
        },
        DeploySearch {
            regex: Some(false),
            ..plain()
        },
        DeploySearch {
            case_sensitive: Some(true),
            ..plain()
        },
        DeploySearch {
            whole_word: Some(true),
            ..plain()
        },
        DeploySearch {
            include_ignored: Some(true),
            ..plain()
        },
    ];
    for action in cases {
        assert!(needs_project_search_view(&action), "{action:?}");
    }
}
