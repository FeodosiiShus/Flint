//! Versioned binary snapshot of the learned model.
//!
//! Layout: `b"FLNGRAM\0"`, `u32` version (little endian), then one zstd frame
//! (with content checksum) holding the payload below. Words are stored as
//! strings, so a snapshot survives changes to the embedded web prior; the
//! prefix trees and hygiene flags are rebuilt on load.
//!
//! ```text
//! f64 total
//! u32 words     { u16 len, utf8, f32 count, u32 raw }
//! u32 contexts  { u32 word, u32 n, n × { u32 word, f32 count } }
//! u32 pairs     { u32 u, u32 v, f32 total, u32 types }        (pair index = position)
//! u32 trigrams  { u32 pair, u32 word, f32 count }
//! u32 tailed    { u32 word, u32 n, n × { u16 len, utf8, f32 count } }
//! u32 prompts   { u32 n, n × u32 word }                        (session cache, oldest first)
//! u32 forgotten { u16 len, utf8 }
//! ```

use std::io::Write;

use anyhow::{Context, bail, ensure};

use super::{
    model::{Model, NONE, Params},
    structures::Followers,
    web::WebPrior,
};

const MAGIC: &[u8; 8] = b"FLNGRAM\0";
/// Current snapshot format.
pub const VERSION: u32 = 1;

/// Payload writer streaming into the zstd encoder through a small buffer;
/// the first I/O error sticks and surfaces from [`Writer::finish`].
struct Writer {
    encoder: zstd::stream::Encoder<'static, Vec<u8>>,
    buf: Vec<u8>,
    error: Option<std::io::Error>,
}

impl Writer {
    fn put(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
        if self.buf.len() >= 1 << 16 {
            self.flush();
        }
    }

    fn flush(&mut self) {
        if self.error.is_none()
            && let Err(error) = self.encoder.write_all(&self.buf)
        {
            self.error = Some(error);
        }
        self.buf.clear();
    }

    fn finish(mut self) -> anyhow::Result<Vec<u8>> {
        self.flush();
        if let Some(error) = self.error {
            return Err(error.into());
        }
        Ok(self.encoder.finish()?)
    }

    fn u16(&mut self, value: u16) {
        self.put(&value.to_le_bytes());
    }

    fn u32(&mut self, value: u32) {
        self.put(&value.to_le_bytes());
    }

    fn len(&mut self, value: usize) {
        self.u32(value as u32);
    }

    fn f32(&mut self, value: f32) {
        self.put(&value.to_le_bytes());
    }

    fn f64(&mut self, value: f64) {
        self.put(&value.to_le_bytes());
    }

    fn text(&mut self, text: &str) {
        // Words are capped far below this by the prose gates' line limit.
        let end = text.floor_char_boundary(usize::from(u16::MAX));
        self.u16(end as u16);
        let bytes = text.as_bytes().get(..end).unwrap_or(&[]);
        self.put(bytes);
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> anyhow::Result<&'a [u8]> {
        let Some(end) = self
            .at
            .checked_add(len)
            .filter(|&end| end <= self.bytes.len())
        else {
            bail!("snapshot truncated");
        };
        let Some(out) = self.bytes.get(self.at..end) else {
            bail!("snapshot truncated");
        };
        self.at = end;
        Ok(out)
    }

    fn array<const N: usize>(&mut self) -> anyhow::Result<[u8; N]> {
        Ok(*self.take(N)?.as_array().expect("take yields N bytes"))
    }

    fn u16(&mut self) -> anyhow::Result<u16> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    fn u32(&mut self) -> anyhow::Result<u32> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    /// A count of following records, bounded by the bytes left.
    fn len(&mut self, min_record: usize) -> anyhow::Result<usize> {
        let n = self.u32()? as usize;
        ensure!(
            n.saturating_mul(min_record) <= self.bytes.len() - self.at,
            "snapshot count out of range"
        );
        Ok(n)
    }

    fn f32(&mut self) -> anyhow::Result<f32> {
        Ok(f32::from_le_bytes(self.array()?))
    }

    fn f64(&mut self) -> anyhow::Result<f64> {
        Ok(f64::from_le_bytes(self.array()?))
    }

    fn text(&mut self) -> anyhow::Result<&'a str> {
        let len = usize::from(self.u16()?);
        std::str::from_utf8(self.take(len)?).context("snapshot word is not UTF-8")
    }

    fn word(&mut self, map: &[u32]) -> anyhow::Result<u32> {
        let at = self.u32()? as usize;
        map.get(at)
            .copied()
            .context("snapshot word index out of range")
    }
}

/// Which ids survive into the snapshot, and each pair's key. Everything the
/// snapshot writes about a word keeps that word.
struct Kept {
    keep: Vec<bool>,
    pair_keys: Vec<u64>,
}

impl Kept {
    fn of(model: &Model) -> Self {
        let n = model.vocab.len();
        let mut keep = vec![false; n];
        for (id, kept) in keep.iter_mut().enumerate() {
            *kept = model.counts.count.get(id).is_some_and(|&c| c > 0.0)
                || model.counts.raw.get(id).is_some_and(|&r| r > 0)
                || model
                    .counts
                    .ctx_slot
                    .get(id)
                    .is_some_and(|&slot| slot != NONE);
        }
        mark(
            &mut keep,
            model.counts.followers.iter().flat_map(|list| &list.ids),
        );
        let mut pair_keys = vec![0u64; model.trigrams.pair_total.len()];
        for (key, pair) in model.trigrams.pairs.iter() {
            if let Some(slot) = pair_keys.get_mut(pair as usize) {
                *slot = key;
            }
            mark_pair(&mut keep, key);
        }
        for (key, _) in model.trigrams.tri.iter() {
            mark_pair(&mut keep, key);
        }
        mark(&mut keep, model.learn_state.tails.ids());
        mark(&mut keep, model.session.prompts.iter().flatten());
        Self { keep, pair_keys }
    }
}

/// Mark ids kept (unknown ids are ignored: they name no word to write).
fn mark<'a>(keep: &mut [bool], ids: impl Iterator<Item = &'a u32>) {
    for &id in ids {
        if let Some(slot) = keep.get_mut(id as usize) {
            *slot = true;
        }
    }
}

/// Mark both words of a pair key.
fn mark_pair(keep: &mut [bool], key: u64) {
    for id in [(key >> 32) as usize, (key & 0xffff_ffff) as usize] {
        if let Some(slot) = keep.get_mut(id) {
            *slot = true;
        }
    }
}

/// Serialize `model`'s learned state.
///
/// # Errors
/// Returns an error when compression fails.
pub fn encode(model: &Model) -> anyhow::Result<Vec<u8>> {
    let kept = Kept::of(model);
    let index = kept.index();
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&VERSION.to_le_bytes());
    let mut w = Writer {
        encoder: zstd::stream::Encoder::new(out, 3)?,
        buf: Vec::with_capacity(1 << 16),
        error: None,
    };
    w.encoder.include_checksum(true)?;
    w.f64(model.counts.total);
    let ctx = EncodeCtx {
        model,
        kept: &kept,
        index: &index,
        w: &mut w,
    };
    let mut ctx = ctx;
    ctx.write_words();
    ctx.write_contexts();
    ctx.write_pairs();
    ctx.write_trigrams();
    ctx.write_tails();
    ctx.write_session();
    w.len(model.forgotten.len());
    for word in &model.forgotten {
        w.text(word);
    }
    w.finish()
}

impl Kept {
    /// Snapshot index per vocabulary id (`NONE` when not kept).
    fn index(&self) -> Vec<u32> {
        let mut index = vec![NONE; self.keep.len()];
        let mut next = 0u32;
        for (id, &kept) in self.keep.iter().enumerate() {
            if kept {
                if let Some(slot) = index.get_mut(id) {
                    *slot = next;
                }
                next += 1;
            }
        }
        index
    }
}

/// Everything snapshot writing needs besides the writer itself.
struct EncodeCtx<'a> {
    model: &'a Model,
    kept: &'a Kept,
    index: &'a [u32],
    w: &'a mut Writer,
}

impl EncodeCtx<'_> {
    /// Write the kept words with their counts.
    fn write_words(&mut self) {
        let model = self.model;
        let w = &mut *self.w;
        w.len(self.kept.keep.iter().filter(|&&k| k).count());
        for id in 0..model.vocab.len() {
            if self.kept.keep.get(id).copied().unwrap_or(false) {
                w.text(model.vocab.word(id as u32));
                w.f32(model.counts.count.get(id).copied().unwrap_or(0.0));
                w.u32(model.counts.raw.get(id).copied().unwrap_or(0));
            }
        }
    }

    /// Write follower contexts and their lists.
    fn write_contexts(&mut self) {
        let model = self.model;
        let index = self.index;
        let w = &mut *self.w;
        let contexts: Vec<(usize, &Followers)> = (0..model.vocab.len())
            .filter(|&id| {
                model
                    .counts
                    .ctx_slot
                    .get(id)
                    .is_some_and(|&slot| slot != NONE)
            })
            .filter_map(|id| {
                let slot = model.counts.ctx_slot.get(id).copied()?;
                model
                    .counts
                    .followers
                    .get(slot as usize)
                    .map(|list| (id, list))
            })
            .collect();
        w.len(contexts.len());
        for (id, list) in contexts {
            w.u32(index.get(id).copied().unwrap_or(NONE));
            w.len(list.ids.iter().zip(&list.counts).count());
            for (&follower, &count) in list.ids.iter().zip(&list.counts) {
                w.u32(index.get(follower as usize).copied().unwrap_or(NONE));
                w.f32(count);
            }
        }
    }

    /// Write pair keys with their totals.
    fn write_pairs(&mut self) {
        let model = self.model;
        let index = self.index;
        let w = &mut *self.w;
        w.len(self.kept.pair_keys.len());
        for (pair, &key) in self.kept.pair_keys.iter().enumerate() {
            w.u32(index.get((key >> 32) as usize).copied().unwrap_or(NONE));
            w.u32(
                index
                    .get((key & 0xffff_ffff) as usize)
                    .copied()
                    .unwrap_or(NONE),
            );
            w.f32(model.trigrams.pair_total.get(pair).copied().unwrap_or(0.0));
            w.u32(model.trigrams.pair_types.get(pair).copied().unwrap_or(0));
        }
    }

    /// Write trigram counts.
    fn write_trigrams(&mut self) {
        let model = self.model;
        let index = self.index;
        let w = &mut *self.w;
        w.len(model.trigrams.tri.len());
        for (key, count) in model.trigrams.tri.iter() {
            w.u32((key >> 32) as u32);
            w.u32(
                index
                    .get((key & 0xffff_ffff) as usize)
                    .copied()
                    .unwrap_or(NONE),
            );
            w.f32(count);
        }
    }

    /// Write case tails.
    fn write_tails(&mut self) {
        let model = self.model;
        let index = self.index;
        let w = &mut *self.w;
        w.len(model.learn_state.tails.len());
        for (&id, forms) in model.learn_state.tails.iter() {
            w.u32(index.get(id as usize).copied().unwrap_or(NONE));
            w.len(forms.len());
            for (form, count) in forms {
                w.text(form);
                w.f32(*count);
            }
        }
    }

    /// Write session prompts.
    fn write_session(&mut self) {
        let model = self.model;
        let index = self.index;
        let w = &mut *self.w;
        w.len(model.session.prompts.len());
        for prompt in &model.session.prompts {
            w.len(prompt.len());
            for &id in prompt {
                w.u32(index.get(id as usize).copied().unwrap_or(NONE));
            }
        }
    }
}

/// Restore a model from a snapshot.
///
/// # Errors
/// Returns an error for an unknown magic or version, or a corrupt payload.
pub fn decode(bytes: &[u8], params: Params, web: &'static WebPrior) -> anyhow::Result<Model> {
    check_header(bytes)?;
    let payload =
        zstd::decode_all(bytes.get(12..).unwrap_or(&[])).context("corrupt n-gram snapshot")?;
    let mut r = Reader {
        bytes: &payload,
        at: 0,
    };
    let (mut model, map) = restored_model(&mut r, params, web)?;
    read_model_sections(&mut r, &mut model, &map)?;
    let (prompts, forgotten) = read_rest(&mut r, &map)?;
    ensure!(r.at == payload.len(), "trailing bytes in n-gram snapshot");
    finish_model(&mut model, prompts, &forgotten);
    Ok(model)
}

/// Contexts, pairs, trigrams and tails, in snapshot order.
fn read_model_sections(r: &mut Reader<'_>, model: &mut Model, map: &[u32]) -> anyhow::Result<()> {
    read_contexts(r, model, map)?;
    let n_pairs = read_pairs(r, model, map)?;
    let mut tri_ctx = DecodeCtx {
        model,
        map,
        n_pairs,
    };
    tri_ctx.read_trigrams(r)?;
    read_tails(r, model, map)
}

/// Session, ranges, hygiene and forgotten words, restored on the model.
fn finish_model(model: &mut Model, prompts: Vec<Vec<u32>>, forgotten: &[&str]) {
    model.restore_session(prompts);
    model.rebuild_ranges();
    model.sweep_hygiene();
    model.restore_forgotten(forgotten);
}

/// Model skeleton with word rows applied, and the snapshot index map.
fn restored_model(
    r: &mut Reader<'_>,
    params: Params,
    web: &'static WebPrior,
) -> anyhow::Result<(Model, Vec<u32>)> {
    let total = r.f64()?;
    let words = read_words(r)?;
    let mut model = Model::with_words(params, web, words.iter().map(|&(word, ..)| word).collect());
    model.counts.total = total;
    let map = fill_words(&mut model, &words)?;
    Ok((model, map))
}

/// Magic and version of the snapshot frame.
fn check_header(bytes: &[u8]) -> anyhow::Result<()> {
    ensure!(
        bytes.get(..8) == Some(MAGIC.as_slice()),
        "not an n-gram snapshot"
    );
    let Some(version_bytes) = bytes.get(8..12) else {
        bail!("not an n-gram snapshot");
    };
    let version = u32::from_le_bytes(match version_bytes.as_array() {
        Some(array) => *array,
        None => bail!("unsupported n-gram snapshot version"),
    });
    ensure!(
        version == VERSION,
        "unsupported n-gram snapshot version {version} (expected {VERSION})"
    );
    Ok(())
}

/// `(word, count, raw)` rows of the snapshot.
fn read_words<'a>(r: &mut Reader<'a>) -> anyhow::Result<Vec<(&'a str, f32, u32)>> {
    let n_words = r.len(10)?;
    let mut words = Vec::with_capacity(n_words);
    for _ in 0..n_words {
        words.push((r.text()?, r.f32()?, r.u32()?));
    }
    Ok(words)
}

/// Apply word rows to the model; returns snapshot index → vocabulary id.
fn fill_words(model: &mut Model, words: &[(&str, f32, u32)]) -> anyhow::Result<Vec<u32>> {
    let mut map = Vec::with_capacity(words.len());
    for (word, count, raw) in words {
        let id = model
            .vocab
            .find(word)
            .context("snapshot word missing from the vocabulary")?;
        if let Some(row) = model.counts.count.get_mut(id as usize) {
            *row = *count;
        }
        if let Some(row) = model.counts.raw.get_mut(id as usize) {
            *row = *raw;
        }
        map.push(id);
    }
    Ok(map)
}

/// Follower contexts of the snapshot.
fn read_contexts(r: &mut Reader<'_>, model: &mut Model, map: &[u32]) -> anyhow::Result<()> {
    for _ in 0..r.len(8)? {
        read_one_context(r, model, map)?;
    }
    Ok(())
}

/// One follower context row, sorted and duplicate-checked.
fn read_one_context(r: &mut Reader<'_>, model: &mut Model, map: &[u32]) -> anyhow::Result<()> {
    let ctx = r.word(map)?;
    let mut order = Vec::new();
    for _ in 0..r.len(8)? {
        order.push((r.word(map)?, r.f32()?));
    }
    order.sort_unstable_by_key(|&(id, _)| id);
    let mut list = Followers::default();
    for &(id, count) in &order {
        ensure!(list.ids.last() != Some(&id), "duplicate snapshot follower");
        list.total += f64::from(count);
        list.ids.push(id);
        list.counts.push(count);
    }
    ensure!(
        model
            .counts
            .ctx_slot
            .get(ctx as usize)
            .copied()
            .unwrap_or(NONE)
            == NONE,
        "duplicate snapshot context"
    );
    let slot = model.counts.followers.len() as u32;
    if let Some(row) = model.counts.ctx_slot.get_mut(ctx as usize) {
        *row = slot;
    }
    model.counts.followers.push(list);
    Ok(())
}

/// Pair rows; returns how many pairs the snapshot holds.
fn read_pairs(r: &mut Reader<'_>, model: &mut Model, map: &[u32]) -> anyhow::Result<usize> {
    let n_pairs = r.len(16)?;
    for pair in 0..n_pairs {
        let (u, v) = (r.word(map)?, r.word(map)?);
        let (slot, fresh) = model
            .trigrams
            .pairs
            .entry(u64::from(u) << 32 | u64::from(v));
        ensure!(fresh, "duplicate snapshot pair");
        *slot = pair as u32;
        let total = r.f32()?;
        let types = r.u32()?;
        model.trigrams.pair_total.push(total);
        model.trigrams.pair_types.push(types);
    }
    Ok(n_pairs)
}

/// Model plus snapshot index while trigram rows are read.
struct DecodeCtx<'a> {
    model: &'a mut Model,
    map: &'a [u32],
    n_pairs: usize,
}

impl DecodeCtx<'_> {
    /// Trigram rows.
    fn read_trigrams(&mut self, r: &mut Reader<'_>) -> anyhow::Result<()> {
        let model = &mut *self.model;
        for _ in 0..r.len(12)? {
            let pair = r.u32()?;
            ensure!(
                (pair as usize) < self.n_pairs,
                "snapshot trigram pair out of range"
            );
            let w = r.word(self.map)?;
            let count = r.f32()?;
            *model
                .trigrams
                .tri
                .entry(u64::from(pair) << 32 | u64::from(w))
                .0 = count;
        }
        Ok(())
    }
}

/// Case-tail rows.
fn read_tails(r: &mut Reader<'_>, model: &mut Model, map: &[u32]) -> anyhow::Result<()> {
    for _ in 0..r.len(8)? {
        let id = r.word(map)?;
        let mut forms = Vec::new();
        for _ in 0..r.len(6)? {
            let form = r.text()?;
            forms.push((form.into(), r.f32()?));
        }
        model.learn_state.tails.insert(id, forms);
    }
    Ok(())
}

/// Session prompts and forgotten words (the tail of the payload).
fn read_rest<'a>(r: &mut Reader<'a>, map: &[u32]) -> anyhow::Result<(Vec<Vec<u32>>, Vec<&'a str>)> {
    let prompts = read_prompts(r, map)?;
    Ok((prompts, read_forgotten(r)?))
}

/// Session prompt rows.
fn read_prompts(r: &mut Reader<'_>, map: &[u32]) -> anyhow::Result<Vec<Vec<u32>>> {
    let mut prompts = Vec::new();
    for _ in 0..r.len(4)? {
        let mut prompt = Vec::new();
        for _ in 0..r.len(4)? {
            prompt.push(r.word(map)?);
        }
        prompts.push(prompt);
    }
    Ok(prompts)
}

/// Forgotten-word rows.
fn read_forgotten<'a>(r: &mut Reader<'a>) -> anyhow::Result<Vec<&'a str>> {
    let mut forgotten = Vec::new();
    for _ in 0..r.len(2)? {
        forgotten.push(r.text()?);
    }
    Ok(forgotten)
}
