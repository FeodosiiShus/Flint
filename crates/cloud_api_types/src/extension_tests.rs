use super::*;
use serde::de::Deserialize;
use serde::de::value::StrDeserializer;
use serde::ser::{self, Serialize, Serializer};
use std::collections::HashSet;
use std::fmt;
use strum::IntoEnumIterator;

#[derive(Debug)]
struct TestSerializeError;

impl fmt::Display for TestSerializeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("unsupported value for variant serializer")
    }
}

impl std::error::Error for TestSerializeError {}

impl ser::Error for TestSerializeError {
    fn custom<T: fmt::Display>(_msg: T) -> Self {
        TestSerializeError
    }
}

struct VariantSerializer;

macro_rules! unsupported {
    ($($name:ident($($arg:ty),*) -> $ret:ty),* $(,)?) => {
        $(
            fn $name(self $(, _: $arg)*) -> Result<Self::Ok, Self::Error> {
                Err(TestSerializeError)
            }
        )*
    };
}

impl Serializer for VariantSerializer {
    type Ok = String;
    type Error = TestSerializeError;
    type SerializeSeq = ser::Impossible<Self::Ok, Self::Error>;
    type SerializeTuple = ser::Impossible<Self::Ok, Self::Error>;
    type SerializeTupleStruct = ser::Impossible<Self::Ok, Self::Error>;
    type SerializeTupleVariant = ser::Impossible<Self::Ok, Self::Error>;
    type SerializeMap = ser::Impossible<Self::Ok, Self::Error>;
    type SerializeStruct = ser::Impossible<Self::Ok, Self::Error>;
    type SerializeStructVariant = ser::Impossible<Self::Ok, Self::Error>;

    unsupported! {
        serialize_bool(bool) -> bool,
        serialize_i8(i8) -> i8,
        serialize_i16(i16) -> i16,
        serialize_i32(i32) -> i32,
        serialize_i64(i64) -> i64,
        serialize_u8(u8) -> u8,
        serialize_u16(u16) -> u16,
        serialize_u32(u32) -> u32,
        serialize_u64(u64) -> u64,
        serialize_f32(f32) -> f32,
        serialize_f64(f64) -> f64,
        serialize_char(char) -> char,
        serialize_str(&str) -> &str,
        serialize_bytes(&[u8]) -> &[u8],
    }

    fn serialize_none(self) -> Result<Self::Ok, Self::Error> {
        Err(TestSerializeError)
    }

    fn serialize_some<T: ?Sized + Serialize>(self, _value: &T) -> Result<Self::Ok, Self::Error> {
        Err(TestSerializeError)
    }

    fn serialize_unit(self) -> Result<Self::Ok, Self::Error> {
        Err(TestSerializeError)
    }

    fn serialize_unit_struct(self, _name: &'static str) -> Result<Self::Ok, Self::Error> {
        Err(TestSerializeError)
    }

    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
    ) -> Result<Self::Ok, Self::Error> {
        Ok(variant.to_owned())
    }

    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        _value: &T,
    ) -> Result<Self::Ok, Self::Error> {
        Err(TestSerializeError)
    }

    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _value: &T,
    ) -> Result<Self::Ok, Self::Error> {
        Err(TestSerializeError)
    }

    fn serialize_seq(self, _len: Option<usize>) -> Result<Self::SerializeSeq, Self::Error> {
        Err(TestSerializeError)
    }

    fn serialize_tuple(self, _len: usize) -> Result<Self::SerializeTuple, Self::Error> {
        Err(TestSerializeError)
    }

    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleStruct, Self::Error> {
        Err(TestSerializeError)
    }

    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleVariant, Self::Error> {
        Err(TestSerializeError)
    }

    fn serialize_map(self, _len: Option<usize>) -> Result<Self::SerializeMap, Self::Error> {
        Err(TestSerializeError)
    }

    fn serialize_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStruct, Self::Error> {
        Err(TestSerializeError)
    }

    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStructVariant, Self::Error> {
        Err(TestSerializeError)
    }
}

fn parse_variant(input: &str) -> Result<ExtensionProvides, strum::ParseError> {
    input.parse()
}

fn deserialize_variant(input: &str) -> Result<ExtensionProvides, serde::de::value::Error> {
    ExtensionProvides::deserialize(StrDeserializer::<serde::de::value::Error>::new(input))
}

fn serialize_variant(value: ExtensionProvides) -> Result<String, TestSerializeError> {
    value.serialize(VariantSerializer)
}

macro_rules! extension_variant_tests {
    ($(($variant:ident, $kebab:literal, $deprecated:literal)),+ $(,)?) => {
        $(
            #[allow(non_snake_case)]
            mod $variant {
                use super::*;
                use crate::ExtensionProvides::$variant;
                use std::collections::HashSet;

                #[test]
                fn display_uses_kebab_case() {
                    assert_eq!($variant.to_string(), $kebab);
                }

                #[test]
                fn from_str_accepts_kebab_case() {
                    assert_eq!(parse_variant($kebab).unwrap(), $variant);
                }

                #[test]
                fn from_str_roundtrips_display_output() {
                    let rendered = $variant.to_string();
                    assert_eq!(parse_variant(&rendered).unwrap(), $variant);
                }

                #[test]
                fn from_str_rejects_pascal_case() {
                    assert!(parse_variant(stringify!($variant)).is_err());
                }

                #[test]
                fn from_str_rejects_uppercase_snake_case() {
                    let candidate = $kebab.replace('-', "_").to_uppercase();
                    assert!(parse_variant(&candidate).is_err());
                }

                #[test]
                fn deserialize_accepts_kebab_case() {
                    assert_eq!(deserialize_variant($kebab).unwrap(), $variant);
                }

                #[test]
                fn deserialize_rejects_pascal_case() {
                    assert!(deserialize_variant(stringify!($variant)).is_err());
                }

                #[test]
                fn deserialize_rejects_snake_case_when_distinct() {
                    let snake = $kebab.replace('-', "_");
                    if snake != $kebab {
                        assert!(deserialize_variant(&snake).is_err());
                    } else {
                        assert!(deserialize_variant("__other__").is_err());
                    }
                }

                #[test]
                fn serialize_produces_kebab_case() {
                    assert_eq!(serialize_variant($variant).unwrap(), $kebab);
                }

                #[test]
                fn is_deprecated_matches_contract() {
                    assert_eq!($variant.is_deprecated(), $deprecated);
                }

                #[test]
                fn hash_and_copy_preserve_identity() {
                    let mut set = HashSet::new();
                    set.insert($variant);
                    let copied = $variant;
                    assert!(set.contains(&copied));
                    assert_eq!(set.len(), 1);
                    set.insert($variant);
                    assert_eq!(set.len(), 1);
                }

                #[test]
                fn ordering_compares_equal_to_itself() {
                    assert_eq!($variant.cmp(&$variant), std::cmp::Ordering::Equal);
                    assert_eq!($variant.partial_cmp(&$variant), Some(std::cmp::Ordering::Equal));
                }
            }
        )+
    };
}

extension_variant_tests!(
    (Languages, "languages", false),
    (Themes, "themes", false),
    (IconThemes, "icon-themes", false),
    (Grammars, "grammars", false),
    (LanguageServers, "language-servers", false),
    (DebugAdapters, "debug-adapters", false),
    (ContextServers, "context-servers", true),
    (AgentServers, "agent-servers", true),
    (SlashCommands, "slash-commands", true),
    (IndexedDocsProviders, "indexed-docs-providers", true),
    (Snippets, "snippets", false),
);

#[test]
fn all_variants_iterate_in_declared_order() {
    assert_eq!(
        ExtensionProvides::iter().collect::<Vec<_>>(),
        vec![
            ExtensionProvides::Languages,
            ExtensionProvides::Themes,
            ExtensionProvides::IconThemes,
            ExtensionProvides::Grammars,
            ExtensionProvides::LanguageServers,
            ExtensionProvides::DebugAdapters,
            ExtensionProvides::ContextServers,
            ExtensionProvides::AgentServers,
            ExtensionProvides::SlashCommands,
            ExtensionProvides::IndexedDocsProviders,
            ExtensionProvides::Snippets,
        ]
    );
}

#[test]
fn distinct_variants_have_distinct_kebab_names() {
    let rendered = ExtensionProvides::iter()
        .map(|variant| variant.to_string())
        .collect::<HashSet<_>>();
    assert_eq!(rendered.len(), ExtensionProvides::iter().count());
}

#[test]
fn every_variant_roundtrips_through_display_and_from_str() {
    for variant in ExtensionProvides::iter() {
        assert_eq!(
            variant.to_string().parse::<ExtensionProvides>().unwrap(),
            variant
        );
    }
}

#[test]
fn every_variant_roundtrips_through_serialize_and_deserialize() {
    for variant in ExtensionProvides::iter() {
        let encoded = serialize_variant(variant).unwrap();
        assert_eq!(deserialize_variant(&encoded).unwrap(), variant);
    }
}

#[test]
fn deprecated_flag_is_false_for_core_asset_variants() {
    for variant in [
        ExtensionProvides::Languages,
        ExtensionProvides::Themes,
        ExtensionProvides::IconThemes,
        ExtensionProvides::Grammars,
        ExtensionProvides::LanguageServers,
        ExtensionProvides::DebugAdapters,
        ExtensionProvides::Snippets,
    ] {
        assert!(
            !variant.is_deprecated(),
            "{variant:?} should not be deprecated"
        );
    }
}

#[test]
fn deprecated_flag_is_true_for_legacy_server_provider_variants() {
    for variant in [
        ExtensionProvides::ContextServers,
        ExtensionProvides::AgentServers,
        ExtensionProvides::SlashCommands,
        ExtensionProvides::IndexedDocsProviders,
    ] {
        assert!(variant.is_deprecated(), "{variant:?} should be deprecated");
    }
}

#[test]
fn deserialize_rejects_empty_string() {
    assert!(deserialize_variant("").is_err());
}

#[test]
fn deserialize_rejects_unknown_value() {
    assert!(deserialize_variant("unknown-provider").is_err());
}

#[test]
fn parse_rejects_trailing_whitespace() {
    assert!(parse_variant("themes ").is_err());
}

#[test]
fn parse_rejects_leading_whitespace() {
    assert!(parse_variant(" themes").is_err());
}

#[test]
fn parse_rejects_mixed_case_input() {
    assert!(parse_variant("Language-servers").is_err());
}

#[test]
fn ordering_follows_enum_declaration_order() {
    let variants = ExtensionProvides::iter().collect::<Vec<_>>();
    for window in variants.windows(2) {
        assert!(window[0] < window[1]);
    }
}

#[test]
fn serialized_names_are_lowercase_and_hyphenated() {
    for variant in ExtensionProvides::iter() {
        let encoded = serialize_variant(variant).unwrap();
        assert_eq!(encoded, encoded.to_lowercase());
        assert!(!encoded.contains('_'));
        assert!(!encoded.contains(' '));
    }
}

#[test]
fn parsed_variant_clones_and_copies_identically() {
    for variant in ExtensionProvides::iter() {
        let parsed = parse_variant(&variant.to_string()).unwrap();
        let cloned = parsed;
        let copied = parsed;
        assert_eq!(cloned, copied);
        assert_eq!(variant, copied);
    }
}
