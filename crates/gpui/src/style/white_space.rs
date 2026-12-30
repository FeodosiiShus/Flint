use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How to handle whitespace in text
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum WhiteSpace {
    /// Normal line wrapping when text overflows the width of the element
    #[default]
    Normal,
    /// No line wrapping, text will overflow the width of the element
    Nowrap,
    /// Line wrapping that moves a link or a path to the next line as a whole, and breaks one
    /// that is longer than a line after its separators. For text that people read.
    KeepTokens,
}
