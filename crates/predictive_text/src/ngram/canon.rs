//! Scoring a spelling's neighbours when folding a rare misspelling into
//! the real word it was meant to be.

use super::{
    model::{NONE, PROFANE, TRUSTED},
    web::WebPrior,
};

/// What is known about the spelling being folded, for scoring a candidate.
pub(super) struct CanonQuery<'a> {
    /// Its typed occurrences, counting the one being learned.
    pub(super) raw: u32,
    pub(super) ratio: u32,
    pub(super) allow_web: bool,
    pub(super) known_to_web: bool,
    pub(super) slips: &'a [u32],
}

/// The per-id tables a fold reads while its scratch is lent out.
pub(super) struct CanonTables<'a> {
    pub(super) raws: &'a [u32],
    pub(super) flags: &'a [u8],
    pub(super) web_ids: &'a [u32],
    pub(super) web: &'a WebPrior,
}

/// One neighbour candidate's table row.
#[derive(Clone, Copy)]
struct CanonRow {
    raw: u32,
    trusted: bool,
    wid: u32,
    web_count: f64,
    profane: bool,
}

impl CanonTables<'_> {
    fn row(&self, other: u32) -> Option<CanonRow> {
        let raw = self.raws.get(other as usize).copied()?;
        let flags = self.flags.get(other as usize).copied().unwrap_or(0);
        let wid = self.web_ids.get(other as usize).copied().unwrap_or(NONE);
        let web_count = if wid == NONE {
            0.0
        } else {
            self.web
                .count
                .get(wid as usize)
                .copied()
                .map_or(0.0, f64::from)
        };
        Some(CanonRow {
            raw,
            trusted: flags & TRUSTED != 0,
            wid,
            web_count,
            profane: flags & PROFANE != 0,
        })
    }

    /// Score of a neighbour the user has typed: frequency first.
    fn personal(&self, query: &CanonQuery<'_>, row: CanonRow) -> Option<f64> {
        if row.raw < query.ratio * query.raw || (!row.trusted && row.raw < 10) {
            return None;
        }
        Some(f64::from(row.raw) * 1e12 + row.web_count)
    }

    /// Score of a neighbour only the web knows: its web count.
    fn web_score(&self, query: &CanonQuery<'_>, row: CanonRow, other: u32) -> Option<f64> {
        if !query.allow_web || row.wid == NONE || !row.trusted || row.profane {
            return None;
        }
        if query.known_to_web && !query.slips.contains(&other) {
            return None;
        }
        Some(row.web_count)
    }

    /// Fold score of the neighbour `other`, or `None` when it may not absorb
    /// the spelling.
    pub(super) fn score(&self, query: &CanonQuery<'_>, other: u32) -> Option<f64> {
        let row = self.row(other)?;
        if row.raw > 0 {
            self.personal(query, row)
        } else {
            self.web_score(query, row, other)
        }
    }
}
