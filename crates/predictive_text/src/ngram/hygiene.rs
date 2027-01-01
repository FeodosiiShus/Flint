//! Spelling-edit enumeration for vocabulary hygiene: which learned spellings
//! are typing slips of real words.

/// The letters a slip can put into `word`: those of its script.
fn alphabet(word: &str) -> impl Iterator<Item = char> {
    let cyrillic = word.chars().any(|c| ('\u{400}'..='\u{4FF}').contains(&c));
    let (letters, extra) = if cyrillic {
        ('а'..='я', "іїєґ")
    } else {
        ('a'..='z', "")
    };
    letters.chain(extra.chars())
}

/// Split `chars` at `at`; `None` when `at` is past the end.
fn split_at(chars: &[char], at: usize) -> Option<(&[char], &[char])> {
    chars.split_at_checked(at)
}

/// Scratch for spelling-edit enumeration: the word, its characters, and the
/// buffer candidates are built in.
pub struct Edits<'a> {
    /// The word being edited.
    pub word: &'a str,
    /// Scratch space for the word's characters.
    pub chars: &'a mut Vec<char>,
    /// Buffer the candidates are built in.
    pub buf: &'a mut String,
}

/// One candidate neighbourhood: the word's characters plus the visitor and
/// buffer the candidate is built in.
struct Neighbourhood<'a> {
    chars: &'a [char],
    buf: &'a mut String,
    visit: &'a mut dyn FnMut(&str),
}

impl Neighbourhood<'_> {
    /// Build `head` + `middle` + `tail` in the buffer and visit it.
    fn emit(&mut self, head: &[char], middle: &[char], tail: &[char]) {
        self.buf.clear();
        self.buf.extend(head.iter());
        self.buf.extend(middle.iter());
        self.buf.extend(tail.iter());
        (self.visit)(self.buf);
    }

    /// Visit `head` + `middle` + `tail` for a cut at `at` and `rest`.
    fn emit_cut(&mut self, at: usize, rest: usize, middle: &[char]) {
        let Some((head, _)) = split_at(self.chars, at) else {
            return;
        };
        let Some((_, tail)) = split_at(self.chars, rest) else {
            return;
        };
        self.emit(head, middle, tail);
    }

    /// Head/tail pair for a cut pair, built into two owned slices' lengths.
    fn cuts(&self, at: usize, rest: usize) -> Option<(usize, usize)> {
        let _ = split_at(self.chars, at)?;
        let _ = split_at(self.chars, rest)?;
        Some((at, rest))
    }

    /// Delete char `i` (never the first or last), when allowed.
    fn delete_at(&mut self, i: usize) {
        let Some(&c) = self.chars.get(i) else {
            return;
        };
        if i == 0 || c == '\'' {
            return;
        }
        self.emit_cut(i, i + 1, &[]);
    }

    /// Transpose chars `i` and `i + 1` (never touching an apostrophe).
    fn transpose_at(&mut self, i: usize) {
        let (Some(&c), Some(&next)) = (self.chars.get(i), self.chars.get(i + 1)) else {
            return;
        };
        if c == next || c == '\'' || next == '\'' {
            return;
        }
        self.emit_cut(i, i + 2, &[next, c]);
    }

    /// Undouble chars `i` and `i + 1` when they touch neither end.
    fn undouble_at(&mut self, i: usize) {
        let (Some(&c), Some(&next)) = (self.chars.get(i), self.chars.get(i + 1)) else {
            return;
        };
        if c != next || i == 0 || i + 1 >= self.chars.len().saturating_sub(1) {
            return;
        }
        self.emit_cut(i, i + 1, &[]);
    }

    /// Substitute char `i` with `letter`.
    fn substitute_at(&mut self, i: usize, letter: char) {
        let Some(_) = self.cuts(i, i + 1) else {
            return;
        };
        self.emit_cut(i, i + 1, &[letter]);
    }

    /// Insert `letter` before char `i`.
    fn insert_at(&mut self, i: usize, letter: char) {
        let Some(_) = self.cuts(i, i) else {
            return;
        };
        self.emit_cut(i, i, &[letter]);
    }

    /// Double char `i` (prefix through `i`, then the suffix from `i`).
    fn double_at(&mut self, i: usize) {
        let Some(_) = self.cuts(i + 1, i) else {
            return;
        };
        self.emit_cut(i + 1, i, &[]);
    }

    /// Deletes and adjacent transposes (never the last char).
    fn delete_transpose(&mut self) {
        for i in 0..self.chars.len().saturating_sub(1) {
            self.delete_at(i);
            self.transpose_at(i);
        }
    }

    /// Adjacent transposes and undoubling.
    fn transpose_undouble(&mut self) {
        for i in 0..self.chars.len().saturating_sub(1) {
            self.transpose_at(i);
            self.undouble_at(i);
        }
    }
}

/// Visit the Damerau edit-distance-1 neighbours of `word` that look like
/// typing slips: deletes, adjacent transposes, substitutions and inserts over
/// the alphabet of the word's script, except
/// - edits of the final character (`subagents`/`subagent`,
///   `truncates`/`truncated` are inflections);
/// - edits of the first character other than a transposition (`gcloud`/`cloud`,
///   `oauth`/`auth` are distinct words);
/// - edits touching an apostrophe (`we're`/`were`, `don't`/`dont`).
///
pub fn for_each_neighbour(edits: Edits<'_>, mut visit: impl FnMut(&str)) {
    edits.chars.clear();
    edits.chars.extend(edits.word.chars());
    let word = edits.word;
    let mut hood = Neighbourhood {
        chars: edits.chars,
        buf: edits.buf,
        visit: &mut visit,
    };
    hood.delete_transpose();
    substitute_all(word, &mut hood);
    insert_all(word, &mut hood);
}

/// Substitutions of inner characters (never the first or last).
fn substitute_all(word: &str, hood: &mut Neighbourhood<'_>) {
    let n = hood.chars.len();
    for i in 1..n.saturating_sub(1) {
        let Some(&current) = hood.chars.get(i) else {
            continue;
        };
        if current == '\'' {
            continue;
        }
        for letter in alphabet(word) {
            if letter != current {
                hood.substitute_at(i, letter);
            }
        }
    }
}

/// Inserts before every character except the first.
fn insert_all(word: &str, hood: &mut Neighbourhood<'_>) {
    for i in 1..hood.chars.len() {
        for letter in alphabet(word) {
            hood.insert_at(i, letter);
        }
    }
}

/// Visit the unmistakable slips among [`for_each_neighbour`]'s edits:
/// adjacent transpositions (`isntead`, `proeprly`) and doubled/undoubled
/// inner letters (`cannonical`, `comit`). Unlike substitutions these rarely
/// turn one real word or jargon term into another (`serde`/`serve`), so they
/// are safe to act on even when the variant is typed often. The relation is
/// symmetric: `b` is a slip of `a` iff `a` is a slip of `b`.
///
pub fn for_each_slip(edits: Edits<'_>, mut visit: impl FnMut(&str)) {
    edits.chars.clear();
    edits.chars.extend(edits.word.chars());
    let mut hood = Neighbourhood {
        chars: edits.chars,
        buf: edits.buf,
        visit: &mut visit,
    };
    hood.transpose_undouble();
    double_all(&mut hood);
}

/// Doubled inner letters.
fn double_all(hood: &mut Neighbourhood<'_>) {
    let n = hood.chars.len();
    for i in 1..n.saturating_sub(1) {
        let Some(&current) = hood.chars.get(i) else {
            continue;
        };
        if current != '\'' {
            hood.double_at(i);
        }
    }
}
