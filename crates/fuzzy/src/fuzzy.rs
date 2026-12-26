#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]
mod char_bag;
mod matcher;
mod paths;
mod strings;

pub use char_bag::CharBag;
pub use paths::{
    PathMatch, PathMatchCandidate, PathMatchCandidateSet, match_fixed_path_set, match_path_sets,
};
pub use strings::{StringMatch, StringMatchCandidate, match_strings};
