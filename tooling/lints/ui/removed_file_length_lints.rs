// Older files still have these attributes. They are known names, but the expectation is unfulfilled,
// which says that it can be removed.
#![expect(file_too_long, reason = "at most 1000 lines")]
#![forbid(file_longer_than_expected)]

fn main() {}
