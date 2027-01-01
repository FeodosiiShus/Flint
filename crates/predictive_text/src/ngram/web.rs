//! Static web prior embedded in the binary: Norvig web unigram and bigram
//! counts plus `/usr/share/dict/words` membership, and the Ukrainian and `ru`
//! frequency lists (see `data/README.md`).
//!
//! `data/web-prior.bin.zst` is omp's artifact: the 150k most frequent lowercase
//! word forms of Norvig's `count_1w` in UTF-8 byte order, their bigrams from
//! `count_2w` (plus the `<S>` sentence-start rows), and dictionary membership.
//! The Cyrillic lists have no bigrams; their words sort after every English
//! one, so the English web ids of the artifact stay valid. It is decoded once
//! per process.

use std::sync::LazyLock;

use anyhow::{Context, bail, ensure};

/// The compressed artifact.
const ARTIFACT: &[u8] = include_bytes!("../../data/web-prior.bin.zst");
const UKRAINIAN_WORDS: &[u8] = include_bytes!("../../data/words-uk.txt.zst");
const RU_WORDS: &[u8] = include_bytes!("../../data/words-ru.txt.zst");
const SHARED_WORDS: &[u8] = include_bytes!("../../data/words-shared.txt.zst");
const MAGIC: &[u8; 4] = b"PIWP";
const VERSION: u32 = 1;
/// Share of real sentence starts that Norvig's `<S> w` rows cover (the
/// research tuning: 0.3 → no change).
const SENTENCE_COVERAGE: f64 = 0.6;
/// Web count from which a word is trusted as a real spelling even outside
/// the dictionary.
pub const TRUSTED_WEB_COUNT: f32 = 200_000.0;

const IN_UKRAINIAN_LIST: u8 = 1;
const IN_RUSSIAN_LIST: u8 = 2;
const IN_BOTH_ORIGINAL_LISTS: u8 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineLanguage {
    Russian,
    Ukrainian,
}

pub fn is_russian_only_letter(letter: char) -> bool {
    matches!(letter, 'э' | 'Э' | 'ы' | 'Ы' | 'ё' | 'Ё' | 'ъ' | 'Ъ')
}

pub fn is_ukrainian_only_letter(letter: char) -> bool {
    matches!(letter, 'і' | 'І' | 'ї' | 'Ї' | 'є' | 'Є' | 'ґ' | 'Ґ')
}

/// Sorted word list as one string plus end offsets.
pub struct SortedWords {
    text: String,
    ends: Vec<u32>,
}

impl SortedWords {
    fn parse(blob: &[u8], count: usize) -> anyhow::Result<Self> {
        let text = std::str::from_utf8(blob).context("web prior: words are not UTF-8")?;
        let mut ends = Vec::with_capacity(count);
        let mut joined = String::with_capacity(text.len());
        for full in text.split_inclusive('\n') {
            let word = full.strip_suffix('\n').unwrap_or(full);
            joined.push_str(word);
            ends.push(joined.len() as u32);
        }
        ensure!(
            ends.len() == count,
            "web prior: expected {count} words, found {}",
            ends.len()
        );
        Ok(Self { text: joined, ends })
    }

    /// Number of words.
    pub const fn len(&self) -> usize {
        self.ends.len()
    }

    fn push(&mut self, word: &str) {
        self.text.push_str(word);
        self.ends.push(self.text.len() as u32);
    }

    fn shrink_to_fit(&mut self) {
        self.text.shrink_to_fit();
        self.ends.shrink_to_fit();
    }

    /// Word `i`; an empty string when it is not stored (a corrupt list).
    #[inline]
    pub fn get(&self, i: usize) -> &str {
        let Some(end) = self.ends.get(i).copied() else {
            return "";
        };
        let start = if i == 0 {
            0
        } else {
            match self.ends.get(i - 1) {
                Some(&previous) => previous as usize,
                None => return "",
            }
        };
        match self.text.get(start..end as usize) {
            Some(word) => word,
            None => {
                log::debug!("web prior: word {i} does not fit its word list");
                ""
            }
        }
    }

    /// Index range of the words starting with `prefix`.
    pub fn range(&self, prefix: &str) -> (usize, usize) {
        let lo = self.lower_bound(prefix);
        // Words starting with `prefix` are contiguous from `lo`.
        let (mut a, mut b) = (lo, self.len());
        while a < b {
            let mid = usize::midpoint(a, b);
            if self.get(mid).starts_with(prefix) {
                a = mid + 1;
            } else {
                b = mid;
            }
        }
        (lo, a)
    }

    /// First index whose word is `>= key`.
    #[inline]
    pub fn lower_bound(&self, key: &str) -> usize {
        let (mut lo, mut hi) = (0, self.len());
        while lo < hi {
            let mid = usize::midpoint(lo, hi);
            if self.get(mid) < key {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
    }

    /// Index of `word`.
    pub fn find(&self, word: &str) -> Option<usize> {
        let at = self.lower_bound(word);
        (at < self.len() && self.get(at) == word).then_some(at)
    }

    /// Heap bytes held by the list.
    #[cfg(test)]
    pub const fn heap_bytes(&self) -> usize {
        self.text.capacity() + self.ends.capacity() * 4
    }
}

/// Web unigram and bigram statistics indexed by web id (lexicographic rank).
pub struct WebPrior {
    /// Vocabulary in byte order.
    pub words: SortedWords,
    /// Norvig count per word.
    pub count: Vec<f32>,
    /// Unigram share `p0` per word.
    pub p0: Vec<f32>,
    /// Cumulative `p0` (`p0_cum[i]` = sum over words `< i`).
    pub p0_cum: Vec<f64>,
    in_dict: Vec<u64>,
    /// Number of words of the English prior; the Cyrillic lists follow them.
    english: usize,
    /// Dictionary words outside the vocabulary.
    dict_only: SortedWords,
    /// Bigram slot per context word (index `len()` = sentence start).
    slot: Vec<u32>,
    /// Follower rows per slot: `start[slot]..start[slot + 1]`.
    start: Vec<u32>,
    /// Follower web ids, ascending within a slot.
    pub follower: Vec<u32>,
    /// `P_web(w | v)` per row.
    pub prob: Vec<f32>,
    /// Covered mass `S(v) = Σ_w P_web(w | v)` per slot (capped at 1).
    pub covered: Vec<f32>,
    language: Vec<u8>,
    ukrainian_only_p0_cum: Vec<f64>,
    russian_only_p0_cum: Vec<f64>,
}

/// No bigram slot.
pub const NO_SLOT: u32 = u32::MAX;

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> anyhow::Result<&'a [u8]> {
        let end = self
            .at
            .checked_add(len)
            .filter(|&end| end <= self.bytes.len());
        let Some(end) = end else {
            bail!("web prior: truncated")
        };
        let Some(out) = self.bytes.get(self.at..end) else {
            bail!("web prior: truncated");
        };
        self.at = end;
        Ok(out)
    }

    fn u32(&mut self) -> anyhow::Result<u32> {
        Ok(u32::from_le_bytes(
            *self.take(4)?.as_array().expect("take yields 4 bytes"),
        ))
    }

    fn f64(&mut self) -> anyhow::Result<f64> {
        Ok(f64::from_le_bytes(
            *self.take(8)?.as_array().expect("take yields 8 bytes"),
        ))
    }

    fn u32s(&mut self, n: usize) -> anyhow::Result<Vec<u32>> {
        Ok(self
            .take(n * 4)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| u32::from_le_bytes(*c))
            .collect())
    }

    fn f32s(&mut self, n: usize) -> anyhow::Result<Vec<f32>> {
        Ok(self
            .take(n * 4)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_le_bytes(*c))
            .collect())
    }

    fn blob(&mut self, count: usize) -> anyhow::Result<&'a [u8]> {
        let Some(rest) = self.bytes.get(self.at..) else {
            bail!("web prior: truncated");
        };
        let mut seen = 0;
        let mut len = 0;
        for (i, &b) in rest.iter().enumerate() {
            if seen == count {
                break;
            }
            if b == b'\n' {
                seen += 1;
                len = i + 1;
            }
        }
        ensure!(seen == count, "web prior: word list truncated");
        self.take(len)
    }
}

impl WebPrior {
    fn decode(artifact: &[u8]) -> anyhow::Result<Self> {
        let raw = zstd::decode_all(artifact).context("web prior: zstd decode")?;
        let mut r = Reader { bytes: &raw, at: 0 };
        ensure!(r.take(4)? == MAGIC, "web prior: bad magic");
        let version = r.u32()?;
        ensure!(
            version == VERSION,
            "web prior: unsupported version {version}"
        );
        let n = r.u32()? as usize;
        let n_dict = r.u32()? as usize;
        let n_ctx = r.u32()? as usize;
        let n_rows = r.u32()? as usize;
        let sentence_total = r.f64()?;
        let count = r.f32s(n)?;
        let dict_bits = r.take(n.div_ceil(8))?;
        let contexts = r.u32s(n_ctx)?;
        let lengths = r.u32s(n_ctx)?;
        let deltas = r.u32s(n_rows)?;
        let counts = r.f32s(n_rows)?;
        let words = SortedWords::parse(r.blob(n)?, n)?;
        let dict_only = SortedWords::parse(r.blob(n_dict)?, n_dict)?;

        let total: f64 = count.iter().map(|&c| f64::from(c)).sum();
        let p0: Vec<f32> = count
            .iter()
            .map(|&c| (f64::from(c) / total) as f32)
            .collect();
        let mut p0_cum = Vec::with_capacity(n + 1);
        let mut acc = 0.0f64;
        p0_cum.push(0.0);
        for &p in &p0 {
            acc += f64::from(p);
            p0_cum.push(acc);
        }
        let mut in_dict = vec![0u64; n.div_ceil(64)];
        for (i, word) in in_dict.iter_mut().enumerate() {
            for byte in 0..8 {
                if let Some(&b) = dict_bits.get(i * 8 + byte) {
                    *word |= u64::from(b) << (byte * 8);
                }
            }
        }

        let Bigrams {
            slot,
            start,
            follower,
            prob,
            covered,
        } = Bigrams::build(&BigramRows {
            contexts: &contexts,
            lengths: &lengths,
            deltas: &deltas,
            counts: &counts,
            unigrams: &count,
            sentence_total,
        })?;
        Ok(Self {
            english: words.len(),
            language: vec![0; n],
            ukrainian_only_p0_cum: Vec::new(),
            russian_only_p0_cum: Vec::new(),
            words,
            count,
            p0,
            p0_cum,
            in_dict,
            dict_only,
            slot,
            start,
            follower,
            prob,
            covered,
        })
    }

    fn decode_all() -> anyhow::Result<Self> {
        let mut prior = Self::decode(ARTIFACT)?;
        let mut extra = std::collections::BTreeMap::<String, (f64, u8)>::new();
        for (list, list_flag) in [
            (UKRAINIAN_WORDS, IN_UKRAINIAN_LIST),
            (RU_WORDS, IN_RUSSIAN_LIST),
        ] {
            let text = zstd::decode_all(list).context("word list: zstd decode")?;
            let text = std::str::from_utf8(&text).context("word list: not UTF-8")?;
            for line in text.lines() {
                let (word, count) = line
                    .split_once(' ')
                    .context("word list: line without a count")?;
                let count: u64 = count.parse().context("word list: bad count")?;
                let entry = extra.entry(word.to_owned()).or_default();
                entry.0 += count as f64;
                entry.1 |= list_flag;
            }
        }
        let shared_blob =
            zstd::decode_all(SHARED_WORDS).context("shared word list: zstd decode")?;
        let shared_text =
            std::str::from_utf8(&shared_blob).context("shared word list: not UTF-8")?;
        let shared: std::collections::BTreeSet<&str> = shared_text
            .lines()
            .filter(|word| !word.is_empty())
            .collect();
        for (word, entry) in &mut extra {
            if shared.contains(word.as_str()) {
                entry.1 |= IN_BOTH_ORIGINAL_LISTS;
            }
        }
        prior.append(&extra)?;
        Ok(prior)
    }

    /// Append words without bigrams. They have to sort after every word
    /// already there, so that no id moves. Their unigram shares are relative to
    /// each other, which keeps the English shares as omp tuned them.
    fn append(
        &mut self,
        extra: &std::collections::BTreeMap<String, (f64, u8)>,
    ) -> anyhow::Result<()> {
        let english = self.len();
        let total: f64 = extra.values().map(|&(count, _)| count).sum();
        let mut cumulative = self.p0_cum.last().copied().unwrap_or(0.0);
        for (word, &(count, flags)) in extra {
            ensure!(
                self.len() == 0 || self.words.get(self.len() - 1) < word.as_str(),
                "word list: {word:?} does not sort after the English prior"
            );
            self.words.push(word);
            self.count.push(count as f32);
            let share = (count / total) as f32;
            self.p0.push(share);
            cumulative += f64::from(share);
            self.p0_cum.push(cumulative);
            self.language.push(flags);
        }
        self.block_language_shares(english);
        self.in_dict.resize(self.len().div_ceil(64), 0);
        // The sentence-start slot stays at index `len()`.
        let sentence_start = self.slot.get(english).copied().unwrap_or(NO_SLOT);
        self.slot.truncate(english);
        self.slot.resize(self.len(), NO_SLOT);
        self.slot.push(sentence_start);
        self.words.shrink_to_fit();
        self.count.shrink_to_fit();
        self.p0.shrink_to_fit();
        self.p0_cum.shrink_to_fit();
        self.slot.shrink_to_fit();
        self.language.shrink_to_fit();
        self.ukrainian_only_p0_cum.shrink_to_fit();
        self.russian_only_p0_cum.shrink_to_fit();
        Ok(())
    }

    /// Cumulative blocked shares per appended word, relative to `english`.
    fn block_language_shares(&mut self, english: usize) {
        let mut ukrainian_blocked = vec![0.0];
        let mut russian_blocked = vec![0.0];
        let (mut ukrainian_total, mut russian_total) = (0.0, 0.0);
        let language = self.language.iter().skip(english).copied();
        let shares = self.p0.iter().skip(english).copied();
        for (flags, share) in language.zip(shares) {
            let share = f64::from(share);
            if flags & IN_UKRAINIAN_LIST != 0
                && flags & IN_RUSSIAN_LIST == 0
                && flags & IN_BOTH_ORIGINAL_LISTS == 0
            {
                ukrainian_total += share;
            }
            if flags & IN_RUSSIAN_LIST != 0
                && flags & IN_UKRAINIAN_LIST == 0
                && flags & IN_BOTH_ORIGINAL_LISTS == 0
            {
                russian_total += share;
            }
            ukrainian_blocked.push(ukrainian_total);
            russian_blocked.push(russian_total);
        }
        self.ukrainian_only_p0_cum = ukrainian_blocked;
        self.russian_only_p0_cum = russian_blocked;
    }

    /// Number of vocabulary words.
    pub const fn len(&self) -> usize {
        self.words.len()
    }

    /// Whether web word `id` is a dictionary word.
    #[inline]
    pub fn in_dict(&self, id: usize) -> bool {
        match self.in_dict.get(id / 64) {
            Some(&bits) => bits >> (id % 64) & 1 == 1,
            None => false,
        }
    }

    /// Whether `word` (lowercase) is a real spelling: in the dictionary, or
    /// at least [`TRUSTED_WEB_COUNT`] on the web. `web_id` is its web id.
    pub fn trusted(&self, word: &str, web_id: Option<usize>) -> bool {
        match web_id {
            Some(id) => {
                self.in_dict(id)
                    || self
                        .count
                        .get(id)
                        .copied()
                        .is_some_and(|count| count >= TRUSTED_WEB_COUNT)
            }
            None => self.dict_only.find(word).is_some(),
        }
    }

    /// Whether `word` (lowercase) is in the English dictionary or one of the
    /// Cyrillic lists.
    pub fn is_dictionary(&self, word: &str) -> bool {
        match self.words.find(word) {
            Some(id) => id >= self.english || self.in_dict(id),
            None => self.dict_only.find(word).is_some(),
        }
    }

    #[inline]
    pub fn is_ukrainian_only(&self, id: usize) -> bool {
        self.language.get(id).is_some_and(|&flags| {
            flags & IN_UKRAINIAN_LIST != 0
                && flags & IN_RUSSIAN_LIST == 0
                && flags & IN_BOTH_ORIGINAL_LISTS == 0
        })
    }

    #[inline]
    pub fn is_russian_only(&self, id: usize) -> bool {
        self.language.get(id).is_some_and(|&flags| {
            flags & IN_RUSSIAN_LIST != 0
                && flags & IN_UKRAINIAN_LIST == 0
                && flags & IN_BOTH_ORIGINAL_LISTS == 0
        })
    }

    pub fn blocked_p0(&self, lo: usize, hi: usize, language: LineLanguage) -> f64 {
        let lo = lo.max(self.english);
        let hi = hi.min(self.len());
        if lo >= hi || self.ukrainian_only_p0_cum.is_empty() {
            return 0.0;
        }
        let cumulative = match language {
            LineLanguage::Russian => &self.ukrainian_only_p0_cum,
            LineLanguage::Ukrainian => &self.russian_only_p0_cum,
        };
        let Some(blocked) = cumulative_sub(cumulative, lo - self.english, hi - self.english) else {
            return 0.0;
        };
        let Some(preferred) = self
            .p0_cum
            .get(hi)
            .zip(self.p0_cum.get(lo))
            .map(|(&hi_cum, &lo_cum)| (hi_cum - lo_cum) - blocked)
        else {
            return 0.0;
        };
        if blocked <= 0.0 || preferred <= 0.0 {
            0.0
        } else {
            blocked
        }
    }

    /// Bigram slot of context web id `id` (`len()` = sentence start).
    #[inline]
    pub fn slot(&self, id: usize) -> u32 {
        match self.slot.get(id) {
            Some(&slot) => slot,
            None => NO_SLOT,
        }
    }

    /// Row range of `slot` (`NO_SLOT` has none).
    #[inline]
    pub fn rows(&self, slot: u32) -> (usize, usize) {
        if slot == NO_SLOT {
            let end = self.follower.len();
            return (end, end);
        }
        row_range(&self.start, slot as usize)
    }

    /// First row of `slot` whose follower id is `>= id`.
    #[inline]
    pub fn lower_row(&self, slot: u32, id: u32) -> usize {
        let (lo, hi) = self.rows(slot);
        match self.follower.get(lo..hi) {
            Some(followers) => lo + followers.partition_point(|&x| x < id),
            None => lo,
        }
    }

    /// `P_web(id | slot)`, 0 when absent.
    #[inline]
    pub fn prob_of(&self, slot: u32, id: u32) -> f32 {
        let at = self.lower_row(slot, id);
        if at >= self.rows(slot).1 {
            return 0.0;
        }
        let (Some(&follower), Some(&prob)) = (self.follower.get(at), self.prob.get(at)) else {
            return 0.0;
        };
        if follower == id { prob } else { 0.0 }
    }

    /// Heap bytes held by the prior.
    #[cfg(test)]
    pub const fn heap_bytes(&self) -> usize {
        self.words.heap_bytes()
            + self.dict_only.heap_bytes()
            + self.count.capacity() * 4
            + self.p0.capacity() * 4
            + self.p0_cum.capacity() * 8
            + self.in_dict.capacity() * 8
            + self.slot.capacity() * 4
            + self.start.capacity() * 4
            + self.follower.capacity() * 4
            + self.prob.capacity() * 4
            + self.covered.capacity() * 4
            + self.language.capacity()
            + self.ukrainian_only_p0_cum.capacity() * 8
            + self.russian_only_p0_cum.capacity() * 8
    }
}

/// The bigram rows as they are stored.
struct BigramRows<'a> {
    contexts: &'a [u32],
    lengths: &'a [u32],
    deltas: &'a [u32],
    counts: &'a [f32],
    unigrams: &'a [f32],
    sentence_total: f64,
}

struct Bigrams {
    slot: Vec<u32>,
    start: Vec<u32>,
    follower: Vec<u32>,
    prob: Vec<f32>,
    covered: Vec<f32>,
}

impl Bigrams {
    fn build(rows: &BigramRows<'_>) -> anyhow::Result<Self> {
        let n = rows.unigrams.len();
        let n_ctx = rows.contexts.len();
        let n_rows = rows.counts.len();
        let mut slot = vec![NO_SLOT; n + 1];
        let mut start = Vec::with_capacity(n_ctx + 1);
        let mut follower = Vec::with_capacity(n_rows);
        let mut prob = Vec::with_capacity(n_rows);
        let mut covered = Vec::with_capacity(n_ctx);
        let mut row = 0usize;
        for (s, (&ctx, &len)) in rows.contexts.iter().zip(rows.lengths).enumerate() {
            let ctx = ctx as usize;
            ensure!(ctx <= n, "web prior: context id out of range");
            if let Some(cell) = slot.get_mut(ctx) {
                *cell = s as u32;
            }
            start.push(row as u32);
            let denominator = denominator_of(rows, ctx, n)?;
            let mut context = ContextRows {
                rows,
                row,
                count: len as usize,
                denominator,
                follower: &mut follower,
                prob: &mut prob,
            };
            let mass = context.mass()?;
            covered.push(mass.min(1.0) as f32);
            row += len as usize;
        }
        ensure!(row == n_rows, "web prior: bigram row count mismatch");
        start.push(row as u32);
        Ok(Self {
            slot,
            start,
            follower,
            prob,
            covered,
        })
    }
}

/// Denominator of one context's rows: the sentence total at `n`, else its
/// unigram count.
fn denominator_of(rows: &BigramRows<'_>, ctx: usize, n: usize) -> anyhow::Result<f64> {
    if ctx == n {
        return Ok(rows.sentence_total / SENTENCE_COVERAGE);
    }
    match rows.unigrams.get(ctx) {
        Some(&unigram) => Ok(f64::from(unigram)),
        None => bail!("web prior: context id out of range"),
    }
}

/// Follower rows of one context; returns their total probability mass.
struct ContextRows<'a> {
    rows: &'a BigramRows<'a>,
    row: usize,
    count: usize,
    denominator: f64,
    follower: &'a mut Vec<u32>,
    prob: &'a mut Vec<f32>,
}

impl ContextRows<'_> {
    fn mass(&mut self) -> anyhow::Result<f64> {
        let n = self.rows.unigrams.len();
        let mut id = 0u32;
        let mut mass = 0.0f64;
        for i in 0..self.count {
            let at = self.row + i;
            let delta = *self
                .rows
                .deltas
                .get(at)
                .context("web prior: bigram rows truncated")?;
            id = if i == 0 { delta } else { id + delta };
            ensure!((id as usize) < n, "web prior: follower id out of range");
            let Some(&count) = self.rows.counts.get(at) else {
                bail!("web prior: bigram rows truncated");
            };
            let p = f64::from(count) / self.denominator;
            self.follower.push(id);
            self.prob.push(p as f32);
            mass += p;
        }
        Ok(mass)
    }
}

/// `cumulative[hi] - cumulative[lo]`, or `None` when either is absent.
fn cumulative_sub(cumulative: &[f64], lo: usize, hi: usize) -> Option<f64> {
    let hi_value = cumulative.get(hi).copied()?;
    let lo_value = cumulative.get(lo).copied()?;
    Some(hi_value - lo_value)
}

/// Row range of `slot` in a `start` table; an absent slot has no rows.
fn row_range(start: &[u32], slot: usize) -> (usize, usize) {
    match (start.get(slot), start.get(slot + 1)) {
        (Some(&lo), Some(&hi)) => {
            let lo = lo as usize;
            (lo, (hi as usize).max(lo))
        }
        _ => match start.last() {
            Some(&end) => (end as usize, end as usize),
            None => (0, 0),
        },
    }
}

/// The process-wide web prior, decoded on first use.
///
/// # Errors
/// Returns an error when the embedded artifact is corrupt (a build defect).
pub fn web_prior() -> anyhow::Result<&'static WebPrior> {
    static PRIOR: LazyLock<Result<WebPrior, String>> =
        LazyLock::new(|| WebPrior::decode_all().map_err(|error| format!("{error:#}")));
    PRIOR.as_ref().map_err(|error| anyhow::anyhow!("{error}"))
}
