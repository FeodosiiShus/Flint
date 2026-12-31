//! Resolves the name typed into a new-file, new-folder or rename field.
//!
//! The typed text is joined onto a directory inside a project, so anything
//! that would leave that directory is rejected instead of being silently
//! reinterpreted underneath it.

use std::{borrow::Cow, path::Path};

use crate::{PathStyle, rel_path::RelPathBuf};

/// A name that cannot be a path relative to its directory.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum NewNameError {
    /// The text is empty or resolves to the directory itself.
    Empty,
    /// The text is an absolute path.
    Absolute,
    /// The text escapes the directory with `..`.
    Escapes,
}

impl NewNameError {
    /// What the user sees for this name.
    pub fn message(&self) -> String {
        match self {
            Self::Empty => "File or directory name cannot be empty.".to_string(),
            Self::Absolute => {
                "File or directory name cannot be an absolute path. Enter a path relative to the selected directory.".to_string()
            }
            Self::Escapes => {
                "File or directory name cannot go outside its directory with “..”.".to_string()
            }
        }
    }
}

/// What the user is warned about, without stopping them.
pub const WHITESPACE_WARNING: &str =
    "File or directory name contains leading or trailing whitespace.";

/// The result of resolving a typed name: the relative path it names and
/// whether the text ends with a separator, marking a new folder.
pub struct ResolvedNewName {
    pub path: RelPathBuf,
    pub ends_with_separator: bool,
    /// The text has leading or trailing whitespace: legal on Unix, filed
    /// under that exact name, but worth a warning.
    pub has_surrounding_whitespace: bool,
}

/// Resolves typed text against `style`, reporting why it cannot simply be
/// joined onto its directory.
pub fn resolve_new_name(filename: &str, style: PathStyle) -> Result<ResolvedNewName, NewNameError> {
    let trimmed = filename.trim();
    if trimmed.is_empty() {
        return Err(NewNameError::Empty);
    }
    let has_surrounding_whitespace = trimmed != filename;
    if style.is_absolute(trimmed) {
        return Err(NewNameError::Absolute);
    }
    let ends_with_separator = filename.ends_with(style.separators_ch());
    let text: Cow<'_, str> = if style == PathStyle::Windows {
        Cow::Owned(filename.replace('\\', "/"))
    } else {
        Cow::Borrowed(filename)
    };
    let check_text: Cow<'_, str> = if style == PathStyle::Windows {
        Cow::Owned(trimmed.replace('\\', "/"))
    } else {
        Cow::Borrowed(trimmed)
    };
    if crate::rel_path::RelPath::new(Path::new(check_text.as_ref()), style).is_err() {
        return Err(NewNameError::Escapes);
    }
    let relative = match crate::rel_path::RelPath::new(Path::new(text.as_ref()), style) {
        Ok(relative) => relative.into_owned(),
        Err(_) => return Err(NewNameError::Escapes),
    };
    if relative.is_empty() {
        return Err(NewNameError::Empty);
    }
    Ok(ResolvedNewName {
        path: relative,
        ends_with_separator,
        has_surrounding_whitespace,
    })
}
