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
        self.put(&text.as_bytes()[..end]);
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
        let out = &self.bytes[self.at..end];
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

/// Serialize `model`'s learned state.
///
/// # Errors
/// Returns an error when compression fails.
pub fn encode(model: &Model) -> anyhow::Result<Vec<u8>> {
    let n = model.vocab.len();
    let (keep, pair_keys) = kept_words(model, n);
    let mut index = vec![NONE; n];
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&VERSION.to_le_bytes());
    let mut encoder = zstd::stream::Encoder::new(out, 3)?;
    encoder.include_checksum(true)?;
    let mut w = Writer {
        encoder,
        buf: Vec::with_capacity(1 << 16),
        error: None,
    };
    w.f64(model.meta.total);
    w.len(keep.iter().filter(|&&k| k).count());
    write_words(
        model,
        &mut KeptWords {
            keep: &keep,
            index: &mut index,
        },
        &mut w,
    );
    write_contexts(model, &index, &mut w);
    write_pairs(
        model,
        &PairWrite {
            pair_keys: &pair_keys,
            index: &index,
        },
        &mut w,
    );
    write_tris(model, &index, &mut w);
    write_tails(model, &index, &mut w);
    write_session_words(model, &index, &mut w);
    w.len(model.meta.forgotten.len());
    for word in &model.meta.forgotten {
        w.text(word);
    }
    w.finish()
}

/// Ids worth keeping in a snapshot, and the pair keys in pair order.
fn kept_words(model: &Model, n: usize) -> (Vec<bool>, Vec<u64>) {
    let mut keep = vec![false; n];
    for (id, kept) in keep.iter_mut().enumerate() {
        *kept = model.counts.count.get(id).is_some_and(|&c| c > 0.0)
            || model.counts.raw.get(id).is_some_and(|&r| r > 0)
            || model
                .counts
                .ctx
                .ctx_slot
                .get(id)
                .is_some_and(|&s| s != NONE);
    }
    mark_follower_words(model, &mut keep);
    let pair_keys = pair_keys_of(model, &mut keep);
    mark_trigram_words(model, &mut keep);
    mark_session_words(model, &mut keep);
    (keep, pair_keys)
}

fn mark_one(keep: &mut [bool], id: usize) {
    if let Some(slot) = keep.get_mut(id) {
        *slot = true;
    }
}

/// Follower ids are kept too.
fn mark_follower_words(model: &Model, keep: &mut [bool]) {
    for list in &model.counts.ctx.followers {
        for &id in &list.ids {
            mark_one(keep, id as usize);
        }
    }
}

/// Pair keys in pair order; their words are kept too.
fn pair_keys_of(model: &Model, keep: &mut [bool]) -> Vec<u64> {
    let mut pair_keys = vec![0u64; model.pair_total.len()];
    for (key, pair) in model.pairs.iter() {
        if let Some(slot) = pair_keys.get_mut(pair as usize) {
            *slot = key;
        }
        mark_one(keep, (key >> 32) as usize);
        mark_one(keep, (key & 0xffff_ffff) as usize);
    }
    pair_keys
}

/// Trigram words and case tails are kept too.
fn mark_trigram_words(model: &Model, keep: &mut [bool]) {
    for (key, _) in model.tri.iter() {
        mark_one(keep, (key & 0xffff_ffff) as usize);
    }
    for &id in model.counts.tails.keys() {
        mark_one(keep, id as usize);
    }
}

fn mark_session_words(model: &Model, keep: &mut [bool]) {
    for prompt in &model.session.prompts {
        for &id in prompt {
            mark_one(keep, id as usize);
        }
    }
}

/// Kept words with the index assigned to each.
struct KeptWords<'a> {
    keep: &'a [bool],
    index: &'a mut [u32],
}

/// Kept words with their counts, and the index assigned to each.
fn write_words(model: &Model, kept: &mut KeptWords<'_>, w: &mut Writer) {
    let (keep, index) = (kept.keep, &mut *kept.index);
    let mut next = 0u32;
    for (id, &kept) in keep.iter().enumerate() {
        if kept {
            if let Some(slot) = index.get_mut(id) {
                *slot = next;
            }
            next += 1;
            w.text(model.vocab.word(id as u32));
            w.f32(model.counts.count.get(id).copied().unwrap_or(0.0));
            w.u32(model.counts.raw.get(id).copied().unwrap_or(0));
        }
    }
}

/// Context follower lists, as stored.
fn write_contexts(model: &Model, index: &[u32], w: &mut Writer) {
    let contexts: Vec<(usize, &Followers)> = (0..model.vocab.len())
        .filter_map(|id| {
            let slot = model.counts.ctx.ctx_slot.get(id).copied()?;
            (slot != NONE)
                .then(|| model.counts.ctx.followers.get(slot as usize))
                .flatten()
                .map(|list| (id, list))
        })
        .collect();
    w.len(contexts.len());
    for (id, list) in contexts {
        w.u32(index.get(id).copied().unwrap_or(NONE));
        w.len(list.ids.len());
        for (&follower, &count) in list.ids.iter().zip(&list.counts) {
            w.u32(index.get(follower as usize).copied().unwrap_or(NONE));
            w.f32(count);
        }
    }
}

/// Pair keys with their word indexes, as stored.
struct PairWrite<'a> {
    pair_keys: &'a [u64],
    index: &'a [u32],
}

/// Pair totals, as stored.
fn write_pairs(model: &Model, pairs: &PairWrite<'_>, w: &mut Writer) {
    let (pair_keys, index) = (pairs.pair_keys, pairs.index);
    w.len(pair_keys.len());
    for (pair, &key) in pair_keys.iter().enumerate() {
        w.u32(index.get((key >> 32) as usize).copied().unwrap_or(NONE));
        w.u32(
            index
                .get((key & 0xffff_ffff) as usize)
                .copied()
                .unwrap_or(NONE),
        );
        w.f32(model.pair_total.get(pair).copied().unwrap_or(0.0));
        w.u32(model.pair_types.get(pair).copied().unwrap_or(0));
    }
}

/// Trigram counts, as stored.
fn write_tris(model: &Model, index: &[u32], w: &mut Writer) {
    w.len(model.tri.len());
    for (key, count) in model.tri.iter() {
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

/// Seen case tails, as stored.
fn write_tails(model: &Model, index: &[u32], w: &mut Writer) {
    w.len(model.counts.tails.len());
    for (&id, forms) in &model.counts.tails {
        w.u32(index.get(id as usize).copied().unwrap_or(NONE));
        w.len(forms.len());
        for (form, count) in forms {
            w.text(form);
            w.f32(*count);
        }
    }
}

/// Session prompts, as stored.
fn write_session_words(model: &Model, index: &[u32], w: &mut Writer) {
    w.len(model.session.prompts.len());
    for prompt in &model.session.prompts {
        w.len(prompt.len());
        for &id in prompt {
            w.u32(index.get(id as usize).copied().unwrap_or(NONE));
        }
    }
}

/// Magic and version of a snapshot.
fn check_header(bytes: &[u8]) -> anyhow::Result<()> {
    ensure!(
        bytes.len() >= 12 && bytes.get(..8) == Some(MAGIC.as_slice()),
        "not an n-gram snapshot"
    );
    let head = bytes.get(..12).context("not an n-gram snapshot")?;
    let v = head.get(8..12).context("not an n-gram snapshot")?;
    let version = u32::from_le_bytes([
        *v.get(0).unwrap_or(&0),
        *v.get(1).unwrap_or(&0),
        *v.get(2).unwrap_or(&0),
        *v.get(3).unwrap_or(&0),
    ]);
    ensure!(
        version == VERSION,
        "unsupported n-gram snapshot version {version} (expected {VERSION})"
    );
    Ok(())
}

/// Words and counts at the head of a snapshot.
fn decode_words(
    r: &mut Reader<'_>,
    params: Params,
    web: &'static WebPrior,
) -> anyhow::Result<(Model, Vec<u32>)> {
    let total = r.f64()?;
    let n_words = r.len(10)?;
    let mut words = Vec::with_capacity(n_words);
    for _ in 0..n_words {
        words.push((r.text()?, r.f32()?, r.u32()?));
    }
    let mut model = Model::with_words(params, web, words.iter().map(|&(word, ..)| word).collect());
    model.meta.total = total;
    let map = word_map(&mut model, &words)?;
    Ok((model, map))
}

/// Snapshot word index -> vocabulary id, with counts applied.
fn word_map(model: &mut Model, words: &[(&str, f32, u32)]) -> anyhow::Result<Vec<u32>> {
    let mut map = Vec::with_capacity(words.len());
    for &(word, count, raw) in words {
        let id = model
            .vocab
            .find(word)
            .context("snapshot word missing from the vocabulary")?;
        if let Some(slot) = model.counts.count.get_mut(id as usize) {
            *slot = count;
        }
        if let Some(slot) = model.counts.raw.get_mut(id as usize) {
            *slot = raw;
        }
        map.push(id);
    }
    Ok(map)
}

/// Contexts, pairs, trigrams, tails and session words of a snapshot.
fn restore_tables<'a>(
    model: &mut Model,
    r: &mut Reader<'a>,
    map: &[u32],
) -> anyhow::Result<(Vec<Vec<u32>>, Vec<&'a str>)> {
    restore_contexts(model, r, map)?;
    let n_pairs = restore_pairs(model, r, map)?;
    restore_tris(model, r, &TriRestore { map, n_pairs })?;
    restore_tails(model, r, map)?;
    restore_session_words(r, map)
}

/// Follower lists of a restored model, in snapshot order.
fn restore_contexts(model: &mut Model, r: &mut Reader<'_>, map: &[u32]) -> anyhow::Result<()> {
    let mut order = Vec::new();
    for _ in 0..r.len(8)? {
        let ctx = r.word(map)?;
        order.clear();
        read_followers(r, map, &mut order)?;
        order.sort_unstable_by_key(|&(id, _)| id);
        let list = follower_list(&order)?;
        ensure!(
            model
                .counts
                .ctx
                .ctx_slot
                .get(ctx as usize)
                .copied()
                .unwrap_or(NONE)
                == NONE,
            "duplicate snapshot context"
        );
        if let Some(slot) = model.counts.ctx.ctx_slot.get_mut(ctx as usize) {
            *slot = model.counts.ctx.followers.len() as u32;
        }
        model.counts.ctx.followers.push(list);
    }
    Ok(())
}

/// Follower rows of one context, in snapshot order.
fn read_followers(
    r: &mut Reader<'_>,
    map: &[u32],
    order: &mut Vec<(u32, f32)>,
) -> anyhow::Result<()> {
    for _ in 0..r.len(8)? {
        order.push((r.word(map)?, r.f32()?));
    }
    Ok(())
}

/// One restored follower list, sorted and deduplicated.
fn follower_list(order: &[(u32, f32)]) -> anyhow::Result<Followers> {
    let mut list = Followers::default();
    for &(id, count) in order {
        ensure!(list.ids.last() != Some(&id), "duplicate snapshot follower");
        list.total += f64::from(count);
        list.ids.push(id);
        list.counts.push(count);
    }
    Ok(list)
}

/// Pair totals of a restored model.
fn restore_pairs(model: &mut Model, r: &mut Reader<'_>, map: &[u32]) -> anyhow::Result<usize> {
    let n_pairs = r.len(16)?;
    for pair in 0..n_pairs {
        let (u, v) = (r.word(map)?, r.word(map)?);
        let (slot, fresh) = model.pairs.entry(u64::from(u) << 32 | u64::from(v));
        ensure!(fresh, "duplicate snapshot pair");
        *slot = pair as u32;
        model.pair_total.push(r.f32()?);
        model.pair_types.push(r.u32()?);
    }
    Ok(n_pairs)
}

/// Trigram rows to restore, with the pair count they must stay under.
struct TriRestore<'a> {
    map: &'a [u32],
    n_pairs: usize,
}

/// Trigram counts of a restored model.
fn restore_tris(
    model: &mut Model,
    r: &mut Reader<'_>,
    restore: &TriRestore<'_>,
) -> anyhow::Result<()> {
    for _ in 0..r.len(12)? {
        let pair = r.u32()?;
        ensure!(
            (pair as usize) < restore.n_pairs,
            "snapshot trigram pair out of range"
        );
        let w = r.word(restore.map)?;
        *model.tri.entry(u64::from(pair) << 32 | u64::from(w)).0 = r.f32()?;
    }
    Ok(())
}

/// Case tails of a restored model.
fn restore_tails(model: &mut Model, r: &mut Reader<'_>, map: &[u32]) -> anyhow::Result<()> {
    for _ in 0..r.len(8)? {
        let id = r.word(map)?;
        let mut forms = Vec::new();
        for _ in 0..r.len(6)? {
            let form = r.text()?;
            forms.push((form.into(), r.f32()?));
        }
        model.counts.tails.insert(id, forms);
    }
    Ok(())
}

/// Session prompts at the end of a snapshot.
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

/// Forgotten words at the end of a snapshot.
fn read_words<'a>(r: &mut Reader<'a>) -> anyhow::Result<Vec<&'a str>> {
    let mut forgotten = Vec::new();
    for _ in 0..r.len(2)? {
        forgotten.push(r.text()?);
    }
    Ok(forgotten)
}

/// Session prompts and forgotten words at the end of a snapshot.
fn restore_session_words<'a>(
    r: &mut Reader<'a>,
    map: &[u32],
) -> anyhow::Result<(Vec<Vec<u32>>, Vec<&'a str>)> {
    let prompts = read_prompts(r, map)?;
    let forgotten = read_words(r)?;
    Ok((prompts, forgotten))
}

/// Final rebuild of a restored model.
fn finish_restore(model: &mut Model, prompts: Vec<Vec<u32>>, forgotten: &[&str]) {
    model.restore_session(prompts);
    model.rebuild_ranges();
    model.sweep_hygiene();
    model.restore_forgotten(forgotten);
}

/// Restore a model from a snapshot.
///
/// # Errors
/// Returns an error for an unknown magic or version, or a corrupt payload.
pub fn decode(bytes: &[u8], params: Params, web: &'static WebPrior) -> anyhow::Result<Model> {
    check_header(bytes)?;
    let rest = bytes.get(12..).context("not an n-gram snapshot")?;
    let payload = zstd::decode_all(rest).context("corrupt n-gram snapshot")?;
    let mut r = Reader {
        bytes: &payload,
        at: 0,
    };
    let (mut model, map) = decode_words(&mut r, params, web)?;
    let (prompts, forgotten) = restore_tables(&mut model, &mut r, &map)?;
    ensure!(r.at == payload.len(), "trailing bytes in n-gram snapshot");
    finish_restore(&mut model, prompts, &forgotten);
    Ok(model)
}
