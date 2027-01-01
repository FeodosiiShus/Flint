//! Hygiene flag bits and the rows they live in. Split out of `model.rs`,
//! which the length limit would otherwise overflow.

/// Flag: a real spelling (dictionary or frequent web word).
pub(super) const TRUSTED: u8 = 1;
/// Flag: a habitual slip of a real word the user types; never suggested.
pub(super) const SHADOWED: u8 = 2;
/// Flag: some misspelling in the vocabulary is one slip away from this word.
pub(super) const WATCH: u8 = 4;
/// Flag: the user asked never to be offered this word.
pub const FORGOTTEN: u8 = 8;
/// Flag: an obscenity; only offered once the user has typed it.
pub(super) const PROFANE: u8 = 16;

/// One hygiene flag byte per word id.
#[derive(Clone, Default)]
pub(super) struct Flags {
    rows: Vec<u8>,
}

impl Flags {
    pub(super) fn new(rows: Vec<u8>) -> Self {
        Self { rows }
    }

    /// Flag byte of `id`, when the row exists.
    pub(super) fn get(&self, id: u32) -> Option<u8> {
        self.rows.get(id as usize).copied()
    }

    /// Whether `id` carries `flag`.
    pub(super) fn has(&self, id: u32, flag: u8) -> bool {
        self.get(id).is_some_and(|row| row & flag != 0)
    }

    /// Set `flag` in the row for `id`, when the row exists.
    pub(super) fn or(&mut self, id: u32, flag: u8) {
        if let Some(row) = self.rows.get_mut(id as usize) {
            *row |= flag;
        }
    }

    /// Clear `flag` in the row for `id`, when the row exists.
    pub(super) fn clear(&mut self, id: u32, flag: u8) {
        if let Some(row) = self.rows.get_mut(id as usize) {
            *row &= !flag;
        }
    }

    /// Append the flags of a newly interned word.
    pub(super) fn push(&mut self, flag: u8) {
        self.rows.push(flag);
    }

    /// Drop the ephemeral hygiene bits, keeping the permanent ones.
    pub(super) fn reset_hygiene(&mut self) {
        for row in &mut self.rows {
            *row &= TRUSTED | PROFANE | FORGOTTEN;
        }
    }

    /// Flags renumbered by `remap` into a vocabulary of `len` words.
    pub(super) fn remapped(&self, remap: &[u32], len: usize) -> Self {
        let mut rows = vec![0u8; len];
        for (old, &flag) in self.rows.iter().enumerate() {
            if let Some(&new) = remap.get(old) {
                if let Some(row) = rows.get_mut(new as usize) {
                    *row = flag;
                }
            }
        }
        Self { rows }
    }

    /// Heap bytes held by the rows.
    #[cfg(test)]
    pub(super) fn heap_bytes(&self) -> usize {
        self.rows.capacity()
    }
}
