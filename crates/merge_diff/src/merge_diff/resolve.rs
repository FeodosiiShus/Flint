use crate::by_word::{WordComparison, compare_words, compare_words_three_way};
use crate::merge_type::{compare_word_merge_contents, get_word_merge_type};
use crate::range::{DiffRange, MergeRange, ThreeSide};
use crate::text::{ComparisonPolicy, is_equal_texts};
use crate::{ComparisonError, NeverCanceled};

struct SimpleHelper<'a> {
    texts: [&'a str; 3],
    new_content: Vec<u8>,
    last: [usize; 3],
}

impl<'a> SimpleHelper<'a> {
    fn new(left: &'a str, base: &'a str, right: &'a str) -> Self {
        Self {
            texts: [left, base, right],
            new_content: Vec::new(),
            last: [0, 0, 0],
        }
    }

    fn text_bytes(&self) -> [&'a [u8]; 3] {
        [
            self.texts[0].as_bytes(),
            self.texts[1].as_bytes(),
            self.texts[2].as_bytes(),
        ]
    }

    fn execute(&mut self, policy: ComparisonPolicy) -> Result<Option<String>, ComparisonError> {
        let options = WordComparison {
            policy,
            cancel: &NeverCanceled,
        };
        let changes = compare_words_three_way(self.texts, options)?;
        for fragment in &changes {
            let base_range = self.next_merge_range([
                fragment.left.start,
                fragment.base.start,
                fragment.right.start,
            ]);
            if self.append_base(&base_range).is_none() {
                return Ok(None);
            }
            let conflict_range =
                self.next_merge_range([fragment.left.end, fragment.base.end, fragment.right.end]);
            match self.append_conflict(&conflict_range, policy) {
                Some(true) => {}
                Some(false) | None => return Ok(None),
            }
        }
        let trailing_range = self.next_merge_range([
            self.texts[0].len(),
            self.texts[1].len(),
            self.texts[2].len(),
        ]);
        if self.append_base(&trailing_range).is_none() {
            return Ok(None);
        }
        Ok(String::from_utf8(std::mem::take(&mut self.new_content)).ok())
    }

    fn next_merge_range(&mut self, ends: [usize; 3]) -> MergeRange {
        let range = MergeRange::new(
            self.last[0]..ends[0],
            self.last[1]..ends[1],
            self.last[2]..ends[2],
        );
        self.last = ends;
        range
    }

    fn append_base(&mut self, range: &MergeRange) -> Option<()> {
        if range.is_empty() {
            return Some(());
        }
        let policy = ComparisonPolicy::Default;
        let side = if self.is_unchanged_range(range, policy) {
            ThreeSide::Base
        } else {
            let conflict_type = get_word_merge_type(range, self.text_bytes(), policy)?;
            if conflict_type.is_change(ThreeSide::Left) {
                ThreeSide::Left
            } else if conflict_type.is_change(ThreeSide::Right) {
                ThreeSide::Right
            } else {
                ThreeSide::Base
            }
        };
        self.append(range, side)
    }

    fn append_conflict(&mut self, range: &MergeRange, policy: ComparisonPolicy) -> Option<bool> {
        let conflict_type = get_word_merge_type(range, self.text_bytes(), policy)?;
        if conflict_type.is_conflict() {
            return Some(false);
        }
        if conflict_type.is_change(ThreeSide::Left) {
            self.append(range, ThreeSide::Left)?;
        } else {
            self.append(range, ThreeSide::Right)?;
        }
        Some(true)
    }

    fn append(&mut self, range: &MergeRange, side: ThreeSide) -> Option<()> {
        let text = self.texts.get(side.index())?;
        let bytes = text.as_bytes();
        let slice = bytes.get(range.side(side))?;
        self.new_content.extend_from_slice(slice);
        Some(())
    }

    fn is_unchanged_range(&self, range: &MergeRange, policy: ComparisonPolicy) -> bool {
        let texts = self.text_bytes();
        compare_word_merge_contents(
            crate::merge_type::MergeContentCompare {
                range,
                policy,
                sides: (ThreeSide::Base, ThreeSide::Left),
            },
            texts,
        ) && compare_word_merge_contents(
            crate::merge_type::MergeContentCompare {
                range,
                policy,
                sides: (ThreeSide::Base, ThreeSide::Right),
            },
            texts,
        )
    }
}

struct GreedyHelper<'a> {
    left_text: &'a str,
    base_text: &'a str,
    right_text: &'a str,
    new_content: Vec<u8>,
    last_base_offset: usize,
    index1: usize,
    index2: usize,
}

impl<'a> GreedyHelper<'a> {
    fn new(left: &'a str, base: &'a str, right: &'a str) -> Self {
        Self {
            left_text: left,
            base_text: base,
            right_text: right,
            new_content: Vec::new(),
            last_base_offset: 0,
            index1: 0,
            index2: 0,
        }
    }

    fn next_change_end(
        &self,
        fragments1: &[DiffRange],
        fragments2: &[DiffRange],
    ) -> (usize, usize, usize) {
        let mut base_offset_end = self.last_base_offset;
        let mut end1 = self.index1;
        let mut end2 = self.index2;
        loop {
            if let Some(next1) = fragments1.get(end1)
                && next1.start1 <= base_offset_end
            {
                base_offset_end = base_offset_end.max(next1.end1);
                end1 += 1;
                continue;
            }
            if let Some(next2) = fragments2.get(end2)
                && next2.start1 <= base_offset_end
            {
                base_offset_end = base_offset_end.max(next2.end1);
                end2 += 1;
                continue;
            }
            break;
        }
        (base_offset_end, end1, end2)
    }

    fn next_base_end(
        &mut self,
        fragments1: &[DiffRange],
        fragments2: &[DiffRange],
    ) -> Option<usize> {
        let change_start1 = fragments1.get(self.index1).map(|fragment| fragment.start1);
        let change_start2 = fragments2.get(self.index2).map(|fragment| fragment.start1);
        match (change_start1, change_start2) {
            (None, None) => None,
            (Some(start1), Some(start2)) => Some(start1.min(start2)),
            (Some(start1), None) => Some(start1),
            (None, Some(start2)) => Some(start2),
        }
    }

    fn execute(&mut self, policy: ComparisonPolicy) -> Result<Option<String>, ComparisonError> {
        let options = WordComparison {
            policy,
            cancel: &NeverCanceled,
        };
        let fragments1 = compare_words(self.base_text, self.left_text, options)?;
        let options = WordComparison {
            policy,
            cancel: &NeverCanceled,
        };
        let fragments2 = compare_words(self.base_text, self.right_text, options)?;
        loop {
            let Some(next_start) = self.next_base_end(&fragments1, &fragments2) else {
                self.append_base(self.base_text.len());
                break;
            };
            self.append_base(next_start);
            if !self.apply_change(policy, &fragments1, &fragments2)? {
                return Ok(None);
            }
        }
        Ok(String::from_utf8(std::mem::take(&mut self.new_content)).ok())
    }

    fn apply_change(
        &mut self,
        policy: ComparisonPolicy,
        fragments1: &[DiffRange],
        fragments2: &[DiffRange],
    ) -> Result<bool, ComparisonError> {
        let (base_offset_end, end1, end2) = self.next_change_end(fragments1, fragments2);
        debug_assert!(self.index1 != end1 || self.index2 != end2);
        let Some(inserted1) = fragments1
            .get(self.index1..end1)
            .and_then(|fragments| inserted_content(fragments, self.left_text))
        else {
            return Ok(false);
        };
        let Some(inserted2) = fragments2
            .get(self.index2..end2)
            .and_then(|fragments| inserted_content(fragments, self.right_text))
        else {
            return Ok(false);
        };
        self.index1 = end1;
        self.index2 = end2;
        self.last_base_offset = base_offset_end;
        Ok(append_inserted(
            &mut self.new_content,
            AppendInsertedInput {
                inserted1: &inserted1,
                inserted2: &inserted2,
                policy,
            },
        ))
    }

    fn append_base(&mut self, end_offset: usize) {
        if self.last_base_offset == end_offset {
            return;
        }
        if end_offset > self.last_base_offset
            && let Some(slice) = self
                .base_text
                .as_bytes()
                .get(self.last_base_offset..end_offset)
        {
            self.new_content.extend_from_slice(slice);
        }
        self.last_base_offset = end_offset;
    }
}

struct AppendInsertedInput<'a> {
    inserted1: &'a [u8],
    inserted2: &'a [u8],
    policy: ComparisonPolicy,
}

fn append_inserted(content: &mut Vec<u8>, input: AppendInsertedInput<'_>) -> bool {
    let AppendInsertedInput {
        inserted1,
        inserted2,
        policy,
    } = input;
    if inserted1.is_empty() && inserted2.is_empty() {
        return true;
    }
    if inserted2.is_empty() {
        content.extend_from_slice(inserted1);
        return true;
    }
    if inserted1.is_empty() {
        content.extend_from_slice(inserted2);
        return true;
    }
    if is_equal_texts(inserted1, inserted2, policy) {
        let shorter = if inserted1.len() <= inserted2.len() {
            inserted1
        } else {
            inserted2
        };
        content.extend_from_slice(shorter);
        return true;
    }
    false
}

fn inserted_content(fragments: &[DiffRange], text: &str) -> Option<Vec<u8>> {
    let mut content = Vec::new();
    let bytes = text.as_bytes();
    for fragment in fragments {
        let slice = bytes.get(fragment.start2..fragment.end2)?;
        content.extend_from_slice(slice);
    }
    Some(content)
}

pub fn try_resolve(left: &str, base: &str, right: &str) -> Option<String> {
    let default_pass = SimpleHelper::new(left, base, right).execute(ComparisonPolicy::Default);
    match default_pass {
        Ok(Some(resolved)) => Some(resolved),
        Ok(None) => SimpleHelper::new(left, base, right)
            .execute(ComparisonPolicy::IgnoreWhitespaces)
            .ok()
            .flatten(),
        Err(_) => None,
    }
}

pub fn try_greedy_resolve(left: &str, base: &str, right: &str) -> Option<String> {
    let default_pass = GreedyHelper::new(left, base, right).execute(ComparisonPolicy::Default);
    match default_pass {
        Ok(Some(resolved)) => Some(resolved),
        Ok(None) => GreedyHelper::new(left, base, right)
            .execute(ComparisonPolicy::IgnoreWhitespaces)
            .ok()
            .flatten(),
        Err(_) => None,
    }
}

pub fn try_resolve_conflict(left: &str, base: &str, right: &str) -> Option<String> {
    try_resolve(left, base, right)
}
