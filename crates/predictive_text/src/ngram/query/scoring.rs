//! The interpolated chain and the words a line's language blocks.

use super::{
    BlockedByLanguage, BlockedMass, BlockedWord, Candidate, CandidateRequest, Ctx, FollowerMass,
    MassSums, blocked_by_language, opposite_exclusive_word,
};
use crate::ngram::structures::Followers;
use crate::ngram::{
    model::{Model, NONE},
    web::NO_SLOT,
};

/// Count of vocabulary word `id` (0 when out of range).
pub(super) fn word_count(model: &Model, id: u32) -> f64 {
    let count = usize::try_from(id)
        .ok()
        .and_then(|at| model.count.get(at))
        .copied()
        .unwrap_or(0.0);
    f64::from(count)
}

/// Counts fed to the chain: one word's, or prefix sums of them.
pub(super) struct ChainCounts {
    pub(super) c1: f64,
    pub(super) p0: f64,
    pub(super) pw: f64,
    pub(super) disc2: f64,
    pub(super) disc3: f64,
}

impl ChainCounts {
    pub(super) fn of(model: &Model, cand: &Candidate) -> Self {
        let p = &model.params;
        Self {
            c1: word_count(model, cand.id),
            p0: model.p0(cand.id),
            pw: f64::from(cand.pw),
            disc2: (f64::from(cand.c2) - p.d2).max(0.0),
            disc3: (f64::from(cand.c3) - p.d3).max(0.0),
        }
    }
}

/// The chain, fed either one word's counts or prefix sums of them.
pub(super) fn interp(model: &Model, ctx: &Ctx<'_>, counts: ChainCounts) -> f64 {
    let ChainCounts {
        c1,
        p0,
        pw,
        disc2,
        disc3,
    } = counts;
    let p = &model.params;
    let p1 = (c1 + p.mu1 * p0) / (model.total + p.mu1);
    let q2 = if ctx.web_slot == NO_SLOT {
        p1
    } else {
        p.web_bigram * pw + (1.0 - ctx.web_s) * p1
    };
    let p2 = if ctx.cv > 0.0 {
        (disc2 + (p.d2 * ctx.tv + p.mu2) * q2) / (ctx.cv + p.mu2)
    } else {
        q2
    };
    if ctx.cuv > 0.0 {
        (disc3 + (p.d3 * ctx.tuv + p.mu3) * p2) / (ctx.cuv + p.mu3)
    } else {
        p2
    }
}

/// Whether `id` is blocked by the line's language.
pub(super) fn blocked_word(model: &Model, blocked: BlockedWord) -> bool {
    let BlockedWord {
        id,
        cache,
        exact_id,
        language,
    } = blocked;
    if id == NONE || cache > 0.0 || Some(id) == exact_id {
        return false;
    }
    opposite_exclusive_word(model, id, language)
}

/// Subtract every blocked candidate's mass from the prefix sums.
pub(super) fn subtract_blocked_mass(model: &Model, blocked: BlockedMass<'_>, sums: &mut MassSums) {
    let BlockedMass {
        cands,
        language,
        exact_id,
    } = blocked;
    if language.is_none() {
        return;
    }
    for cand in cands {
        if blocked_by_language(
            model,
            BlockedByLanguage {
                cand,
                language,
                exact_id,
            },
        ) {
            sums.sum_c1 -= word_count(model, cand.id);
            sums.disc2 -= (f64::from(cand.c2) - model.params.d2).max(0.0);
            sums.disc3 -= (f64::from(cand.c3) - model.params.d3).max(0.0);
            sums.sum_pw -= f64::from(cand.pw);
        }
    }
    sums.sum_c1 = sums.sum_c1.max(0.0);
    sums.disc2 = sums.disc2.max(0.0);
    sums.disc3 = sums.disc3.max(0.0);
    sums.sum_pw = sums.sum_pw.max(0.0);
}

/// Chain score of one candidate.
pub(super) fn chain_score(model: &Model, ctx: &Ctx<'_>, cand: &Candidate) -> f64 {
    interp(model, ctx, ChainCounts::of(model, cand))
}

/// A candidate request for `id` with follower counts to be looked up.
pub(super) fn plain_request<'c>(ctx: &'c Ctx<'c>, id: u32) -> CandidateRequest<'c> {
    CandidateRequest {
        ctx,
        id,
        c2: None,
        pw: None,
    }
}

/// Count stored at pair `pair` (`NONE` or out of range has none).
pub(super) fn pair_value(values: &[f32], pair: u32) -> f64 {
    f64::from(pair_at(values, pair))
}

/// Count stored at pair `pair` in an integer table.
pub(super) fn pair_value_i64(values: &[u32], pair: u32) -> f64 {
    f64::from(pair_at(values, pair))
}

pub(super) fn pair_at<T: Copy>(values: &[T], pair: u32) -> T
where
    T: Default,
{
    if pair == NONE {
        return T::default();
    }
    usize::try_from(pair)
        .ok()
        .and_then(|at| values.get(at))
        .copied()
        .unwrap_or_default()
}

/// Covered web share of `slot`, scaled by the web-bigram weight.
pub(super) fn covered_share(model: &Model, web_slot: u32) -> f64 {
    if web_slot == NO_SLOT {
        return 0.0;
    }
    f64::from(
        usize::try_from(web_slot)
            .ok()
            .and_then(|at| model.web.covered.get(at))
            .copied()
            .unwrap_or(0.0),
    ) * model.params.web_bigram
}

/// Follower id at `at` within `[at, end)`, or `u32::MAX` past the end.
pub(super) fn follower_at(followers: Option<&Followers>, at: usize, end: usize) -> u32 {
    if at >= end {
        return u32::MAX;
    }
    followers
        .and_then(|f| f.ids.get(at))
        .copied()
        .unwrap_or(u32::MAX)
}

/// Vocabulary id of web follower row `at` within `[at, end)`.
pub(super) fn web_follower_at(model: &Model, at: usize, end: usize) -> u32 {
    if at >= end {
        return u32::MAX;
    }
    model
        .web
        .follower
        .get(at)
        .and_then(|&wid| {
            usize::try_from(wid)
                .ok()
                .and_then(|slot| model.web_to_id.get(slot))
                .copied()
        })
        .unwrap_or(u32::MAX)
}

/// `P_web(id | slot)` for vocabulary id `id`.
pub(super) fn web_prob(model: &Model, slot: u32, id: u32) -> f32 {
    let Some(&wid) = usize::try_from(id).ok().and_then(|at| model.web_id.get(at)) else {
        return 0.0;
    };
    if wid == NONE {
        0.0
    } else {
        model.web.prob_of(slot, wid)
    }
}

/// Cursors of one merge-join step.
pub(super) struct MergeStep<'c> {
    pub(super) ctx: &'c Ctx<'c>,
    pub(super) a: &'c mut usize,
    pub(super) a_end: usize,
    pub(super) b: &'c mut usize,
    pub(super) b_end: usize,
}

impl super::Scratch {
    /// One merge-join step: advance the smaller follower id and score it.
    pub(super) fn merge_step(&mut self, model: &Model, step: MergeStep<'_>) -> FollowerMass {
        let MergeStep {
            ctx,
            a,
            a_end,
            b,
            b_end,
        } = step;
        let p = &model.params;
        let ida = follower_at(ctx.followers, *a, a_end);
        let idb = web_follower_at(model, *b, b_end);
        let id = ida.min(idb);
        let c2 = if ida == id {
            let at = *a;
            *a += 1;
            ctx.followers
                .and_then(|f| f.counts.get(at))
                .copied()
                .unwrap_or(0.0)
        } else {
            0.0
        };
        let pw = if idb == id {
            let at = *b;
            *b += 1;
            model.web.prob.get(at).copied().unwrap_or(0.0)
        } else {
            0.0
        };
        if id == u32::MAX {
            return FollowerMass::default();
        }
        let Some(at) = self.candidate(
            model,
            CandidateRequest {
                ctx,
                id,
                c2: Some(c2),
                pw: Some(pw),
            },
        ) else {
            return FollowerMass::default();
        };
        let Some(cand) = self.cands.get(at).copied() else {
            return FollowerMass::default();
        };
        FollowerMass {
            disc2: (f64::from(c2) - p.d2).max(0.0),
            sum_pw: f64::from(pw),
            disc3: (f64::from(cand.c3) - p.d3).max(0.0),
        }
    }
}
