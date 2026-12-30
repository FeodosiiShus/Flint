//! Minimal stand-in for the real `serde_json` crate. Like there, reading a
//! missing key gives `Null`, and only `IndexMut` panics.

use std::ops::{Index, IndexMut};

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
