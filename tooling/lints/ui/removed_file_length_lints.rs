// The attributes that older files still have must not warn.
#![expect(file_too_long, reason = "at most 1000 lines")]
#![forbid(file_longer_than_expected)]

fn main() {}
