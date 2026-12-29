use std::time::Duration;

use serde_json::Value;

use crate::thread::MIN_GENERATING;

const ASCII_CHARS_PER_TOKEN: f64 = 4.;
const OTHER_CHARS_PER_TOKEN: f64 = 2.;
const UTF8_LEADING_BYTE: u8 = 0xC0;
const LIVE_RATE_MIN_TOKENS: f64 = 1.;

pub(in crate::thread) fn estimated_tokens(text: &str) -> f64 {
    let (ascii, other) = text
        .bytes()
        .fold((0_usize, 0_usize), |(ascii, other), byte| {
            if byte.is_ascii() {
                (ascii + 1, other)
            } else if byte >= UTF8_LEADING_BYTE {
                (ascii, other + 1)
            } else {
                (ascii, other)
            }
        });
    ascii as f64 / ASCII_CHARS_PER_TOKEN + other as f64 / OTHER_CHARS_PER_TOKEN
}

pub(in crate::thread) fn estimated_argument_tokens(argument: &Value) -> f64 {
    match argument {
        Value::String(text) => estimated_tokens(text),
        Value::Array(items) => items.iter().map(estimated_argument_tokens).sum(),
        Value::Object(fields) => fields
            .iter()
            .map(|(name, value)| estimated_tokens(name) + estimated_argument_tokens(value))
            .sum(),
        Value::Null | Value::Bool(_) | Value::Number(_) => 0.,
    }
}

pub(in crate::thread) fn live_token_rate(generating: Duration, tokens: f64) -> Option<f64> {
    (generating >= MIN_GENERATING && tokens >= LIVE_RATE_MIN_TOKENS)
        .then(|| tokens / generating.as_secs_f64())
}
