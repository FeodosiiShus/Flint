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
        if let Some(bytes) = text.as_bytes().get(..end) {
            self.put(bytes);
        }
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
        let bytes = self.take(N)?;
        let mut out = [0u8; N];
        out.copy_from_slice(bytes);
        Ok(out)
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
            n.saturating_mul(min_record) <= self.bytes.len().saturating_sub(self.at),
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
    let (keep, pair_keys) = kept_ids(model);
    let index = build_index(&keep);
    let mut w = make_writer()?;
    w.f64(model.total);
    write_words(model, &keep, &index, &mut w);
    write_contexts(model, &index, &mut w)?;
    write_pairs(
        model,
        PairWrite {
            index: &index,
            pair_keys: &pair_keys,
        },
        &mut w,
    )?;
    write_trigrams(model, &index, &mut w)?;
    write_tails(model, &index, &mut w)?;
    write_prompts(model, &index, &mut w)?;
    write_forgotten(model, &mut w);
    w.finish()
}

fn make_writer() -> anyhow::Result<Writer> {
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&VERSION.to_le_bytes());
    let mut encoder = zstd::stream::Encoder::new(out, 3)?;
    encoder.include_checksum(true)?;
    Ok(Writer {
        encoder,
        buf: Vec::with_capacity(1 << 16),
        error: None,
    })
}

fn kept_ids(model: &Model) -> (Vec<bool>, Vec<u64>) {
    let n = model.vocab.len();
    let mut keep = vec![false; n];
    for (id, kept) in keep.iter_mut().enumerate() {
        let Some(count) = model.count.get(id).copied() else {
            continue;
        };
        let Some(raw) = model.raw.get(id).copied() else {
            continue;
        };
        let Some(ctx_slot) = model.ctx_slot.get(id).copied() else {
            continue;
        };
        *kept = count > 0.0 || raw > 0 || ctx_slot != NONE;
    }
    mark_followers(&mut keep, model);
    let pair_keys = mark_pairs(&mut keep, model);
    mark_trigrams_tails_sessions(&mut keep, model);
    (keep, pair_keys)
}

fn mark_followers(keep: &mut [bool], model: &Model) {
    for list in &model.followers {
        for &id in &list.ids {
            mark_kept(keep, id as usize);
        }
    }
}

fn mark_pairs(keep: &mut [bool], model: &Model) -> Vec<u64> {
    let mut pair_keys = vec![0u64; model.pair_total.len()];
    for (key, pair) in model.pairs.iter() {
        if let Some(slot) = pair_keys.get_mut(pair as usize) {
            *slot = key;
        }
        mark_kept(keep, (key >> 32) as usize);
        mark_kept(keep, (key & 0xffff_ffff) as usize);
    }
    pair_keys
}

fn mark_trigrams_tails_sessions(keep: &mut [bool], model: &Model) {
    for (key, _) in model.tri.iter() {
        mark_kept(keep, (key & 0xffff_ffff) as usize);
    }
    for &id in model.tails.keys() {
        mark_kept(keep, id as usize);
    }
    for prompt in &model.session.prompts {
        for &id in prompt {
            mark_kept(keep, id as usize);
        }
    }
}

fn build_index(keep: &[bool]) -> Vec<u32> {
    let mut index = vec![NONE; keep.len()];
    let mut next = 0u32;
    for (id, kept) in keep.iter().copied().enumerate() {
        if kept && let Some(slot) = index.get_mut(id) {
            *slot = next;
            next += 1;
        }
    }
    index
}

fn write_words(model: &Model, keep: &[bool], index: &[u32], w: &mut Writer) {
    w.len(keep.iter().filter(|&&k| k).count());
    for (id, kept) in keep.iter().copied().enumerate() {
        if !kept || index.get(id).copied().unwrap_or(NONE) == NONE {
            continue;
        }
        w.text(model.vocab.word(id as u32));
        w.f32(model.count.get(id).copied().unwrap_or(0.0));
        w.u32(model.raw.get(id).copied().unwrap_or(0));
    }
}

fn write_contexts(model: &Model, index: &[u32], w: &mut Writer) -> anyhow::Result<()> {
    let contexts = collect_contexts(model, model.vocab.len())?;
    w.len(contexts.len());
    for (id, list) in contexts {
        w.u32(remapped_index(index, id)?);
        w.len(list.ids.len());
        for (&follower, &count) in list.ids.iter().zip(&list.counts) {
            w.u32(remapped_index(index, follower as usize)?);
            w.f32(count);
        }
    }
    Ok(())
}

struct PairWrite<'a> {
    index: &'a [u32],
    pair_keys: &'a [u64],
}

fn write_pairs(model: &Model, pairs: PairWrite<'_>, w: &mut Writer) -> anyhow::Result<()> {
    w.len(pairs.pair_keys.len());
    for (pair, &key) in pairs.pair_keys.iter().enumerate() {
        w.u32(remapped_index(pairs.index, (key >> 32) as usize)?);
        w.u32(remapped_index(pairs.index, (key & 0xffff_ffff) as usize)?);
        w.f32(model.pair_total.get(pair).copied().unwrap_or(0.0));
        w.u32(model.pair_types.get(pair).copied().unwrap_or(0));
    }
    Ok(())
}

fn write_trigrams(model: &Model, index: &[u32], w: &mut Writer) -> anyhow::Result<()> {
    w.len(model.tri.len());
    for (key, count) in model.tri.iter() {
        w.u32((key >> 32) as u32);
        w.u32(remapped_index(index, (key & 0xffff_ffff) as usize)?);
        w.f32(count);
    }
    Ok(())
}

fn write_tails(model: &Model, index: &[u32], w: &mut Writer) -> anyhow::Result<()> {
    w.len(model.tails.len());
    for (&id, forms) in &model.tails {
        w.u32(remapped_index(index, id as usize)?);
        w.len(forms.len());
        for (form, count) in forms {
            w.text(form);
            w.f32(*count);
        }
    }
    Ok(())
}

fn write_prompts(model: &Model, index: &[u32], w: &mut Writer) -> anyhow::Result<()> {
    w.len(model.session.prompts.len());
    for prompt in &model.session.prompts {
        w.len(prompt.len());
        for &id in prompt {
            w.u32(remapped_index(index, id as usize)?);
        }
    }
    Ok(())
}

fn write_forgotten(model: &Model, w: &mut Writer) {
    w.len(model.forgotten.len());
    for word in &model.forgotten {
        w.text(word);
    }
}

fn mark_kept(keep: &mut [bool], id: usize) {
    if let Some(slot) = keep.get_mut(id) {
        *slot = true;
    }
}

fn collect_contexts(model: &Model, n: usize) -> anyhow::Result<Vec<(usize, &Followers)>> {
    let mut contexts = Vec::new();
    for id in 0..n {
        let Some(slot) = model.ctx_slot.get(id).copied() else {
            bail!("snapshot model has missing context slot");
        };
        if slot == NONE {
            continue;
        }
        let Some(list) = model.followers.get(slot as usize) else {
            bail!("snapshot model references a missing follower list");
        };
        contexts.push((id, list));
    }
    Ok(contexts)
}

fn remapped_index(index: &[u32], id: usize) -> anyhow::Result<u32> {
    index
        .get(id)
        .copied()
        .filter(|&value| value != NONE)
        .context("snapshot model references a missing word id")
}

/// Restore a model from a snapshot.
///
/// # Errors
/// Returns an error for an unknown magic or version, or a corrupt payload.
pub fn decode(bytes: &[u8], params: Params, web: &'static WebPrior) -> anyhow::Result<Model> {
    let payload = decode_payload(bytes)?;
    let mut r = Reader {
        bytes: &payload,
        at: 0,
    };
    let (mut model, map) = read_words(&mut r, params, web)?;
    let mut ctx = DecodeCtx {
        map: &map,
        model: &mut model,
    };
    read_contexts(&mut r, &mut ctx)?;
    let n_pairs = read_pairs(&mut r, &mut ctx)?;
    read_trigrams(&mut r, &mut ctx, n_pairs)?;
    read_tails(&mut r, &mut ctx)?;
    let prompts = read_prompts(&mut r, &map)?;
    let forgotten = read_forgotten(&mut r)?;
    ensure!(r.at == r.bytes.len(), "trailing bytes in n-gram snapshot");
    model.restore_session(prompts);
    model.rebuild_ranges();
    model.sweep_hygiene();
    model.restore_forgotten(&forgotten);
    Ok(model)
}

fn decode_payload(bytes: &[u8]) -> anyhow::Result<Vec<u8>> {
    ensure!(
        bytes.len() >= 12 && bytes.get(..8) == Some(MAGIC.as_slice()),
        "not an n-gram snapshot"
    );
    let version = read_u32(bytes, 8).context("snapshot header truncated")?;
    ensure!(
        version == VERSION,
        "unsupported n-gram snapshot version {version} (expected {VERSION})"
    );
    let payload_bytes = bytes.get(12..).context("snapshot header truncated")?;
    zstd::decode_all(payload_bytes).context("corrupt n-gram snapshot")
}

struct DecodeCtx<'a> {
    map: &'a [u32],
    model: &'a mut Model,
}

fn read_words(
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
    model.total = total;
    let map = build_word_map(&mut model, &words)?;
    Ok((model, map))
}

fn build_word_map(model: &mut Model, words: &[(&str, f32, u32)]) -> anyhow::Result<Vec<u32>> {
    let mut map = Vec::with_capacity(words.len());
    for &(word, count, raw) in words {
        let id = model
            .vocab
            .find(word)
            .context("snapshot word missing from the vocabulary")?;
        let Some(count_slot) = model.count.get_mut(id as usize) else {
            bail!("snapshot word index out of range");
        };
        *count_slot = count;
        let Some(raw_slot) = model.raw.get_mut(id as usize) else {
            bail!("snapshot word index out of range");
        };
        *raw_slot = raw;
        map.push(id);
    }
    Ok(map)
}

fn read_contexts(r: &mut Reader<'_>, ctx: &mut DecodeCtx<'_>) -> anyhow::Result<()> {
    for _ in 0..r.len(8)? {
        let ctx_word = r.word(ctx.map)?;
        let list = read_follower_list(r, ctx.map)?;
        let Some(ctx_slot) = ctx.model.ctx_slot.get_mut(ctx_word as usize) else {
            bail!("snapshot context out of range");
        };
        ensure!(*ctx_slot == NONE, "duplicate snapshot context");
        *ctx_slot = ctx.model.followers.len() as u32;
        ctx.model.followers.push(list);
    }
    Ok(())
}

fn read_follower_list(r: &mut Reader<'_>, map: &[u32]) -> anyhow::Result<Followers> {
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
    Ok(list)
}

fn read_pairs(r: &mut Reader<'_>, ctx: &mut DecodeCtx<'_>) -> anyhow::Result<usize> {
    let n_pairs = r.len(16)?;
    for pair in 0..n_pairs {
        let (u, v) = (r.word(ctx.map)?, r.word(ctx.map)?);
        let (slot, fresh) = ctx.model.pairs.entry(u64::from(u) << 32 | u64::from(v));
        ensure!(fresh, "duplicate snapshot pair");
        *slot = pair as u32;
        ctx.model.pair_total.push(r.f32()?);
        ctx.model.pair_types.push(r.u32()?);
    }
    Ok(n_pairs)
}

fn read_trigrams(
    r: &mut Reader<'_>,
    ctx: &mut DecodeCtx<'_>,
    n_pairs: usize,
) -> anyhow::Result<()> {
    for _ in 0..r.len(12)? {
        let pair = r.u32()?;
        ensure!(
            (pair as usize) < n_pairs,
            "snapshot trigram pair out of range"
        );
        let w = r.word(ctx.map)?;
        *ctx.model.tri.entry(u64::from(pair) << 32 | u64::from(w)).0 = r.f32()?;
    }
    Ok(())
}

fn read_tails(r: &mut Reader<'_>, ctx: &mut DecodeCtx<'_>) -> anyhow::Result<()> {
    for _ in 0..r.len(8)? {
        let id = r.word(ctx.map)?;
        let mut forms = Vec::new();
        for _ in 0..r.len(6)? {
            let form = r.text()?;
            forms.push((form.into(), r.f32()?));
        }
        ctx.model.tails.insert(id, forms);
    }
    Ok(())
}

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

fn read_forgotten<'a>(r: &mut Reader<'a>) -> anyhow::Result<Vec<&'a str>> {
    let mut forgotten = Vec::new();
    for _ in 0..r.len(2)? {
        forgotten.push(r.text()?);
    }
    Ok(forgotten)
}

fn read_u32(bytes: &[u8], at: usize) -> Option<u32> {
    let end = at.checked_add(4)?;
    let chunk = bytes.get(at..end)?;
    let mut out = [0u8; 4];
    out.copy_from_slice(chunk);
    Some(u32::from_le_bytes(out))
}
