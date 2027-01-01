//! Minimal stand-in for the real `serde_json` crate. Like there, reading a
//! missing key gives `Null`, and only `IndexMut` panics.

use std::fmt;
use std::ops::{Index, IndexMut};

pub mod error {
    use std::fmt;

    #[derive(Debug)]
    pub struct Error;

    impl fmt::Display for Error {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "serde_json error")
        }
    }

    impl std::error::Error for Error {}
}

pub use error::Error;


pub enum Value {
    Null,
    Object(Vec<(String, Value)>),
}

impl Index<&str> for Value {
    type Output = Value;

    fn index(&self, key: &str) -> &Value {
        static NULL: Value = Value::Null;
        match self {
            Value::Null => &NULL,
            Value::Object(entries) => entries
                .iter()
                .find(|(name, _)| name == key)
                .map_or(&NULL, |(_, value)| value),
        }
    }
}

impl IndexMut<&str> for Value {
    fn index_mut(&mut self, _key: &str) -> &mut Value {
        unimplemented!()
    }
}
