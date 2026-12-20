use super::*;

macro_rules! valid_oid_cases {
    ($($name:ident: $input:expr => ($full:expr, $short:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let oid = $input.parse::<Oid>().expect("expected a valid oid");
                assert_eq!(oid.to_string(), $full);
                assert_eq!(oid.display_short(), $short);
                assert_eq!(oid.as_bytes().len(), $full.len() / 2);
                assert_eq!(oid.is_zero(), $full.bytes().all(|byte| byte == b'0'));
                assert_eq!(Oid::try_from($input).unwrap(), oid);
                assert_eq!($full.parse::<Oid>().unwrap(), oid);
                assert_eq!(
                    serde_json::to_string(&oid).unwrap(),
                    format!("\"{}\"", $full)
                );
                assert_eq!(
                    serde_json::from_str::<Oid>(&format!("\"{}\"", $full)).unwrap(),
                    oid
                );
            }
        )*
    };
}

valid_oid_cases! {
    oid_parses_zero_sha1: "0000000000000000000000000000000000000000" => ("0000000000000000000000000000000000000000", "0000000"),
    oid_parses_full_sha1_hex: "0123456789abcdef0123456789abcdef01234567" => ("0123456789abcdef0123456789abcdef01234567", "0123456"),
    oid_parses_uppercase_sha1_as_lowercase: "ABCDEF0123456789ABCDEF0123456789ABCDEF01" => ("abcdef0123456789abcdef0123456789abcdef01", "abcdef0"),
    oid_parses_single_hex_digit: "a" => ("a000000000000000000000000000000000000000", "a000000"),
    oid_parses_two_hex_digits: "1f" => ("1f00000000000000000000000000000000000000", "1f00000"),
    oid_parses_short_seven_digits: "abc1234" => ("abc1234000000000000000000000000000000000", "abc1234"),
    oid_parses_odd_length_three_digits: "abc" => ("abc0000000000000000000000000000000000000", "abc0000"),
    oid_parses_odd_length_five_digits: "13579" => ("1357900000000000000000000000000000000000", "1357900"),
    oid_parses_thirty_nine_hex_digits: "0123456789abcdef0123456789abcdef0123456" => ("0123456789abcdef0123456789abcdef01234560", "0123456"),
    oid_parses_mixed_case_short_prefix: "AbCdEf0" => ("abcdef0000000000000000000000000000000000", "abcdef0"),
    oid_parses_sha256_zero: "0000000000000000000000000000000000000000000000000000000000000000" => ("0000000000000000000000000000000000000000000000000000000000000000", "0000000"),
    oid_parses_full_sha256_hex: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef" => ("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", "0123456"),
    oid_parses_uppercase_sha256_as_lowercase: "FEDCBA9876543210FEDCBA9876543210FEDCBA9876543210FEDCBA9876543210" => ("fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210", "fedcba9"),
}

macro_rules! invalid_oid_cases {
    ($($name:ident: $input:expr => $fragment:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let error = $input.parse::<Oid>().expect_err("expected invalid oid");
                assert!(
                    error.to_string().contains($fragment),
                    "unexpected error for {:?}: {error}",
                    $input
                );
                assert!(Oid::try_from($input).is_err());
                assert!(serde_json::from_str::<Oid>(&format!("\"{}\"", $input)).is_err());
            }
        )*
    };
}

invalid_oid_cases! {
    oid_rejects_empty_input: "" => "hex length",
    oid_rejects_forty_one_digits: "0123456789abcdef0123456789abcdef012345678" => "hex length",
    oid_rejects_sixty_three_digits: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcde" => "hex length",
    oid_rejects_sixty_five_digits: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0" => "hex length",
    oid_rejects_leading_space: " 0123456789abcdef0123456789abcdef01234567" => "hex length",
    oid_rejects_trailing_space: "0123456789abcdef0123456789abcdef01234567 " => "hex length",
    oid_rejects_non_hex_g: "g" => "invalid hex digit",
    oid_rejects_non_hex_z: "zz" => "invalid hex digit",
    oid_rejects_underscore: "0123_456" => "invalid hex digit",
    oid_rejects_dash: "dead-beef" => "invalid hex digit",
    oid_rejects_plus: "abc+def" => "invalid hex digit",
    oid_rejects_unicode: "é" => "invalid hex digit",
    oid_rejects_invalid_char_in_sha1: "0123456789abcdef0123456789abcdef0123456x" => "invalid hex digit",
    oid_rejects_invalid_char_in_sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdeg" => "invalid hex digit",
}

#[test]
fn oid_from_bytes_accepts_sha1_length() {
    let bytes = [0x11u8; 20];
    let oid = Oid::from_bytes(&bytes).unwrap();
    assert_eq!(oid.as_bytes(), &bytes);
    assert_eq!(oid.to_string(), "11".repeat(20));
}

#[test]
fn oid_from_bytes_accepts_sha256_length() {
    let bytes: Vec<u8> = (0..32).collect();
    let oid = Oid::from_bytes(&bytes).unwrap();
    assert_eq!(oid.as_bytes(), bytes.as_slice());
    assert_eq!(oid.to_string().len(), 64);
}

macro_rules! invalid_byte_len_cases {
    ($($name:ident: $len:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let bytes = vec![0u8; $len];
                let error = Oid::from_bytes(&bytes).expect_err("expected invalid byte length");
                assert!(error.to_string().contains("invalid git oid byte length"));
            }
        )*
    };
}

invalid_byte_len_cases! {
    oid_from_bytes_rejects_zero_bytes: 0,
    oid_from_bytes_rejects_one_byte: 1,
    oid_from_bytes_rejects_nineteen_bytes: 19,
    oid_from_bytes_rejects_twenty_one_bytes: 21,
    oid_from_bytes_rejects_thirty_one_bytes: 31,
    oid_from_bytes_rejects_thirty_three_bytes: 33,
    oid_from_bytes_rejects_sixty_four_bytes: 64,
}

#[test]
fn oid_from_bytes_preserves_trailing_zeroes() {
    let mut bytes = [0u8; 20];
    bytes[0] = 0xaa;
    bytes[19] = 0xff;
    let oid = Oid::from_bytes(&bytes).unwrap();
    assert_eq!(oid.to_string(), format!("aa{}ff", "00".repeat(18)));
    assert_eq!(oid.display_short(), "aa00000");
}

#[test]
fn oid_from_bytes_sha256_preserves_high_bytes() {
    let mut bytes = [0u8; 32];
    bytes[31] = 0x0f;
    let oid = Oid::from_bytes(&bytes).unwrap();
    assert_eq!(oid.to_string().len(), 64);
    assert!(oid.to_string().ends_with("0f"));
    assert_eq!(oid.display_short(), "0000000");
}

#[test]
fn oid_is_zero_is_false_when_last_byte_is_set() {
    let mut bytes = [0u8; 20];
    bytes[19] = 1;
    assert!(!Oid::from_bytes(&bytes).unwrap().is_zero());
}

#[test]
fn oid_is_zero_is_false_for_sha256_with_first_byte_set() {
    let mut bytes = [0u8; 32];
    bytes[0] = 1;
    assert!(!Oid::from_bytes(&bytes).unwrap().is_zero());
}

#[test]
fn oid_zero_has_zero_short_display() {
    let oid = Oid::from_bytes(&[0u8; 20]).unwrap();
    assert!(oid.is_zero());
    assert_eq!(oid.display_short(), "0000000");
}

#[test]
fn oid_into_u32_uses_first_four_bytes_native_endian() {
    let mut bytes = [0u8; 20];
    bytes[..5].copy_from_slice(&[1, 2, 3, 4, 0x99]);
    let oid = Oid::from_bytes(&bytes).unwrap();
    assert_eq!(u32::from(oid), u32::from_ne_bytes([1, 2, 3, 4]));
}

#[test]
fn oid_into_usize_uses_first_eight_bytes_native_endian() {
    let mut bytes = [0u8; 20];
    bytes[..9].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8, 0xaa]);
    let oid = Oid::from_bytes(&bytes).unwrap();
    assert_eq!(
        usize::from(oid),
        u64::from_ne_bytes([1, 2, 3, 4, 5, 6, 7, 8]) as usize
    );
}

#[test]
fn oid_into_u32_for_zero_oid_is_zero() {
    let oid = Oid::from_bytes(&[0u8; 20]).unwrap();
    assert_eq!(u32::from(oid), 0);
}

#[test]
fn oid_debug_matches_display() {
    let oid = "abcdef1234567".parse::<Oid>().unwrap();
    assert_eq!(format!("{oid:?}"), oid.to_string());
}

#[test]
fn oid_index_starts_empty() {
    let index = OidIndex::default();
    assert_eq!(index.len(), 0);
    assert!(index.is_empty());
}

#[test]
fn oid_index_with_capacity_is_still_empty() {
    let index = OidIndex::with_capacity(16);
    assert_eq!(index.len(), 0);
    assert!(index.is_empty());
}

#[test]
fn oid_index_finds_single_inserted_oid() {
    let oid = "1111111111111111111111111111111111111111"
        .parse::<Oid>()
        .unwrap();
    let list = [oid];
    let mut index = OidIndex::default();
    index.insert(oid, 0, |position| list.get(position).copied());
    assert_eq!(
        index.get(&oid, |position| list.get(position).copied()),
        Some(0)
    );
    assert_eq!(index.len(), 1);
}

#[test]
fn oid_index_keeps_first_position_for_duplicate_sha() {
    let oid = "2222222222222222222222222222222222222222"
        .parse::<Oid>()
        .unwrap();
    let list = [oid, oid];
    let mut index = OidIndex::default();
    index.insert(oid, 0, |position| list.get(position).copied());
    index.insert(oid, 1, |position| list.get(position).copied());
    assert_eq!(index.len(), 1);
    assert_eq!(
        index.get(&oid, |position| list.get(position).copied()),
        Some(0)
    );
}

#[test]
fn oid_index_finds_multiple_distinct_oids() {
    let oids: Vec<Oid> = (0..16u8)
        .map(|number| Oid::from_bytes(&[number; 20]).unwrap())
        .collect();
    let mut index = OidIndex::default();
    let mut list = Vec::new();
    for (position, oid) in oids.iter().enumerate() {
        list.push(*oid);
        index.insert(*oid, position, |position| list.get(position).copied());
    }
    for (position, oid) in oids.iter().enumerate() {
        assert_eq!(
            index.get(oid, |position| list.get(position).copied()),
            Some(position)
        );
    }
}

#[test]
fn oid_index_returns_none_for_missing_oid() {
    let present = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        .parse::<Oid>()
        .unwrap();
    let missing = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
        .parse::<Oid>()
        .unwrap();
    let list = [present];
    let mut index = OidIndex::default();
    index.insert(present, 0, |position| list.get(position).copied());
    assert_eq!(
        index.get(&missing, |position| list.get(position).copied()),
        None
    );
}

#[test]
fn oid_index_rejects_lookup_when_sha_at_disagrees() {
    let stored = "cccccccccccccccccccccccccccccccccccccccc"
        .parse::<Oid>()
        .unwrap();
    let queried = "dddddddddddddddddddddddddddddddddddddddd"
        .parse::<Oid>()
        .unwrap();
    let list = [stored];
    let mut index = OidIndex::default();
    index.insert(stored, 0, |position| list.get(position).copied());
    assert_eq!(index.get(&stored, |_| Some(queried)), None);
}

#[test]
fn oid_index_clone_keeps_positions() {
    let oid = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee"
        .parse::<Oid>()
        .unwrap();
    let list = [oid];
    let mut index = OidIndex::default();
    index.insert(oid, 0, |position| list.get(position).copied());
    let cloned = index.clone();
    assert_eq!(
        cloned.get(&oid, |position| list.get(position).copied()),
        Some(0)
    );
    assert_eq!(cloned.len(), 1);
}

#[test]
fn oid_index_handles_zero_oid() {
    let zero = Oid::from_bytes(&[0u8; 20]).unwrap();
    let list = [zero];
    let mut index = OidIndex::default();
    index.insert(zero, 0, |position| list.get(position).copied());
    assert_eq!(
        index.get(&zero, |position| list.get(position).copied()),
        Some(0)
    );
}

#[test]
fn oid_index_handles_sha256_oid() {
    let oid = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
        .parse::<Oid>()
        .unwrap();
    let list = [oid];
    let mut index = OidIndex::default();
    index.insert(oid, 0, |position| list.get(position).copied());
    assert_eq!(
        index.get(&oid, |position| list.get(position).copied()),
        Some(0)
    );
}

#[test]
fn run_hook_pre_commit_string_is_stable() {
    assert_eq!(RunHook::PreCommit.as_str(), "pre-commit");
}

#[test]
fn run_hook_pre_commit_proto_value_is_zero() {
    assert_eq!(RunHook::PreCommit.to_proto(), 0);
}

#[test]
fn run_hook_from_proto_zero_is_pre_commit() {
    assert!(matches!(RunHook::from_proto(0), Some(RunHook::PreCommit)));
}

#[test]
fn run_hook_from_proto_one_is_none() {
    assert!(RunHook::from_proto(1).is_none());
}

#[test]
fn run_hook_from_proto_negative_is_none() {
    assert!(RunHook::from_proto(-1).is_none());
}

#[test]
fn run_hook_from_proto_max_is_none() {
    assert!(RunHook::from_proto(i32::MAX).is_none());
}

#[test]
fn short_sha_length_is_seven() {
    assert_eq!(SHORT_SHA_LENGTH, 7);
}

#[test]
fn git_directory_constants_match_git_layout() {
    assert_eq!(DOT_GIT, ".git");
    assert_eq!(GITIGNORE, ".gitignore");
    assert_eq!(REFS_DIR, "refs");
    assert_eq!(OBJECTS_DIR, "objects");
    assert_eq!(REBASE_MERGE_DIR, "rebase-merge");
    assert_eq!(REBASE_APPLY_DIR, "rebase-apply");
    assert_eq!(LOGS_REF_STASH, "logs/refs/stash");
    assert_eq!(REPO_EXCLUDE, "info/exclude");
}

#[test]
fn oid_from_str_error_message_reports_actual_length() {
    let error = "abcde".repeat(9).parse::<Oid>().unwrap_err().to_string();
    assert!(error.contains("got 45"));
}
