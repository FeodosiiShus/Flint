use std::cmp::Ordering;

use rayon::iter::IntoParallelIterator;

use super::*;

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct WeightSummary(usize);

impl ContextLessSummary for WeightSummary {
    fn zero() -> Self {
        WeightSummary(0)
    }

    fn add_summary(&mut self, other: &Self) {
        self.0 += other.0;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Weighted(usize);

impl Item for Weighted {
    type Summary = WeightSummary;

    fn summary(&self, _cx: ()) -> Self::Summary {
        WeightSummary(self.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Key(usize);

impl Default for Key {
    fn default() -> Self {
        Key(0)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct KeySummary(Key);

impl ContextLessSummary for KeySummary {
    fn zero() -> Self {
        KeySummary(Key(0))
    }

    fn add_summary(&mut self, other: &Self) {
        if other.0.0 != 0 {
            self.0 = other.0.clone();
        }
    }
}

impl<'a> Dimension<'a, KeySummary> for Key {
    fn zero(_cx: ()) -> Self {
        Key(0)
    }

    fn add_summary(&mut self, summary: &'a KeySummary, _cx: ()) {
        if summary.0.0 != 0 {
            *self = summary.0.clone();
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct KeyedValue {
    key: usize,
    value: &'static str,
}

impl Item for KeyedValue {
    type Summary = KeySummary;

    fn summary(&self, _cx: ()) -> Self::Summary {
        KeySummary(Key(self.key))
    }
}

impl KeyedItem for KeyedValue {
    type Key = Key;

    fn key(&self) -> Self::Key {
        Key(self.key)
    }
}

macro_rules! weighted_case {
    ($name:ident, [$($value:expr),*]) => {
        #[test]
        fn $name() {
            let values: Vec<Weighted> = vec![$(Weighted($value)),*];
            let tree = SumTree::from_iter(values.clone(), ());
            let expected_sum: usize = 0 $(+ $value)*;
            assert_eq!(tree.items(()), values);
            assert_eq!(tree.summary().0, expected_sum);
            assert_eq!(tree.extent::<WeightSummary>(()).0, expected_sum);
            assert_eq!(tree.is_empty(), values.is_empty());
            assert_eq!(tree.first(), values.first());
            assert_eq!(tree.last(), values.last());
            assert_eq!(tree.iter().cloned().collect::<Vec<_>>(), values);
            assert_eq!(tree, SumTree::from_iter(values.clone(), ()));
        }
    };
}

weighted_case!(weighted_empty, []);
weighted_case!(weighted_single, [10]);
weighted_case!(weighted_two, [10, 20]);
weighted_case!(weighted_four, [1, 2, 3, 4]);
weighted_case!(weighted_five, [1, 2, 3, 4, 5]);
weighted_case!(weighted_eight, [10, 20, 30, 40, 50, 60, 70, 80]);
weighted_case!(weighted_nine, [1, 2, 3, 4, 5, 6, 7, 8, 9]);
weighted_case!(
    weighted_twenty,
    [
        1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20
    ]
);
weighted_case!(weighted_zeroes, [0, 0, 0]);
weighted_case!(weighted_zeros_then_values, [0, 5, 0, 10, 0]);
weighted_case!(weighted_large, [1000, 2000, 3000]);

#[test]
fn weighted_default_tree_is_empty() {
    let tree: SumTree<Weighted> = SumTree::default();
    assert!(tree.is_empty());
    assert_eq!(tree.first(), None);
    assert_eq!(tree.last(), None);
    assert_eq!(tree.items(()), Vec::<Weighted>::new());
    assert_eq!(tree.summary().0, 0);
    assert_eq!(tree.extent::<WeightSummary>(()), WeightSummary(0));
    assert_eq!(tree.iter().count(), 0);
}

#[test]
fn weighted_from_item_and_from_summary() {
    let tree = SumTree::from_item(Weighted(7), ());
    assert_eq!(tree.items(()), vec![Weighted(7)]);
    assert_eq!(tree.extent::<WeightSummary>(()).0, 7);
    assert_eq!(tree.last_summary(), Some(&WeightSummary(7)));
    let empty = SumTree::<Weighted>::from_summary(WeightSummary(42));
    assert_eq!(empty.summary().0, 42);
    assert!(empty.is_empty());
    assert_eq!(empty.first(), None);
    assert_eq!(empty.iter().count(), 0);
}

#[test]
fn weighted_push_and_extend() {
    let mut tree = SumTree::new(());
    tree.push(Weighted(1), ());
    tree.push(Weighted(2), ());
    assert_eq!(tree.items(()), vec![Weighted(1), Weighted(2)]);
    tree.extend(vec![Weighted(3), Weighted(4), Weighted(5)], ());
    assert_eq!(tree.summary().0, 15);
    assert_eq!(tree.items(()).len(), 5);
    assert_eq!(tree.last(), Some(&Weighted(5)));
}

#[test]
fn weighted_par_extend_preserves_order() {
    let mut tree = SumTree::new(());
    let values: Vec<Weighted> = (1..=20).map(Weighted).collect();
    tree.par_extend(values.clone(), ());
    assert_eq!(tree.items(()), values);
    assert_eq!(tree.summary().0, 210);
}

#[test]
fn weighted_from_par_iter_preserves_order() {
    let values: Vec<Weighted> = (1..=30).map(|value| Weighted(value * 2)).collect();
    let tree = SumTree::from_par_iter(values.clone().into_par_iter(), ());
    assert_eq!(tree.items(()), values);
    assert_eq!(tree.summary().0, 930);
}

#[test]
fn weighted_append_trees() {
    let left = SumTree::from_iter(vec![Weighted(1), Weighted(2)], ());
    let right = SumTree::from_iter(vec![Weighted(3), Weighted(4)], ());
    let mut combined = left.clone();
    combined.append(right, ());
    assert_eq!(
        combined.items(()),
        vec![Weighted(1), Weighted(2), Weighted(3), Weighted(4)]
    );
    assert_eq!(combined.summary().0, 10);
    let mut empty = SumTree::new(());
    empty.append(left.clone(), ());
    assert_eq!(empty, left);
    let mut original = left.clone();
    original.append(SumTree::new(()), ());
    assert_eq!(original, left);
}

#[test]
fn weighted_append_large_trees() {
    let left = SumTree::from_iter((1..=50).map(Weighted), ());
    let right = SumTree::from_iter((51..=100).map(Weighted), ());
    let mut combined = left;
    combined.append(right, ());
    assert_eq!(combined.items(()).len(), 100);
    assert_eq!(combined.summary().0, 5050);
    assert_eq!(combined.first(), Some(&Weighted(1)));
    assert_eq!(combined.last(), Some(&Weighted(100)));
}

#[test]
fn weighted_update_last_and_first() {
    let mut tree = SumTree::from_iter(vec![Weighted(1), Weighted(2), Weighted(3)], ());
    tree.update_last(|item| item.0 = 30, ());
    assert_eq!(tree.last(), Some(&Weighted(30)));
    assert_eq!(tree.summary().0, 33);
    tree.update_first(|item| item.0 = 10, ());
    assert_eq!(tree.first(), Some(&Weighted(10)));
    assert_eq!(tree.summary().0, 42);
}

#[test]
fn weighted_update_last_on_empty_is_noop() {
    let mut tree = SumTree::<Weighted>::new(());
    tree.update_last(|item| item.0 = 99, ());
    tree.update_first(|item| item.0 = 99, ());
    assert!(tree.is_empty());
    assert_eq!(tree.summary().0, 0);
}

#[test]
fn weighted_debug_format() {
    let tree = SumTree::from_iter(vec![Weighted(1), Weighted(2)], ());
    let debug = format!("{tree:?}");
    assert!(debug.starts_with("SumTree("));
    assert!(debug.contains("Weighted"));
}

#[test]
fn weighted_cursor_initial_state() {
    let tree = SumTree::from_iter(vec![Weighted(10), Weighted(20), Weighted(30)], ());
    let cursor = tree.cursor::<WeightSummary>(());
    assert_eq!(cursor.start().0, 0);
    assert!(!cursor.did_seek());
}

#[test]
fn weighted_cursor_slice_and_iterate() {
    let tree = SumTree::from_iter(
        vec![
            Weighted(10),
            Weighted(20),
            Weighted(30),
            Weighted(40),
            Weighted(50),
        ],
        (),
    );
    let mut cursor = tree.cursor::<WeightSummary>(());
    let slice = cursor.slice(&WeightSummary(30), Bias::Right);
    assert_eq!(slice.items(()), vec![Weighted(10), Weighted(20)]);
    assert_eq!(cursor.start().0, 30);
    assert_eq!(cursor.item(), Some(&Weighted(30)));
    assert_eq!(cursor.prev_item(), Some(&Weighted(20)));
    assert_eq!(cursor.next_item(), Some(&Weighted(40)));
    cursor.next();
    assert_eq!(cursor.item(), Some(&Weighted(40)));
    assert_eq!(cursor.start().0, 60);
    cursor.next();
    assert_eq!(cursor.item(), Some(&Weighted(50)));
    cursor.next();
    assert_eq!(cursor.item(), None);
    assert_eq!(cursor.prev_item(), Some(&Weighted(50)));
    cursor.prev();
    assert_eq!(cursor.item(), Some(&Weighted(50)));
    cursor.prev();
    assert_eq!(cursor.item(), Some(&Weighted(40)));
    cursor.prev();
    assert_eq!(cursor.item(), Some(&Weighted(30)));
    cursor.prev();
    assert_eq!(cursor.item(), Some(&Weighted(20)));
    cursor.prev();
    assert_eq!(cursor.item(), Some(&Weighted(10)));
    cursor.prev();
    assert_eq!(cursor.item(), None);
    assert_eq!(cursor.next_item(), Some(&Weighted(10)));
}

#[test]
fn weighted_cursor_seek_bias_left_right() {
    let tree = SumTree::from_iter(
        vec![Weighted(10), Weighted(20), Weighted(30), Weighted(40)],
        (),
    );
    let mut cursor = tree.cursor::<WeightSummary>(());
    cursor.seek(&WeightSummary(30), Bias::Left);
    assert_eq!(cursor.item(), Some(&Weighted(20)));
    assert_eq!(cursor.start().0, 10);
    cursor.seek(&WeightSummary(30), Bias::Right);
    assert_eq!(cursor.item(), Some(&Weighted(30)));
    assert_eq!(cursor.start().0, 30);
    cursor.seek(&WeightSummary(0), Bias::Left);
    assert_eq!(cursor.item(), Some(&Weighted(10)));
    cursor.seek(&WeightSummary(100), Bias::Right);
    assert_eq!(cursor.item(), None);
    assert_eq!(cursor.start().0, 100);
}

#[test]
fn weighted_cursor_reset_restores_zero() {
    let tree = SumTree::from_iter(vec![Weighted(10), Weighted(20)], ());
    let mut cursor = tree.cursor::<WeightSummary>(());
    cursor.next();
    assert_eq!(cursor.item(), Some(&Weighted(10)));
    assert!(cursor.did_seek());
    cursor.reset();
    assert!(!cursor.did_seek());
    assert_eq!(cursor.start().0, 0);
    cursor.next();
    assert_eq!(cursor.item(), Some(&Weighted(10)));
}

#[test]
fn weighted_cursor_summary_between_offsets() {
    let tree = SumTree::from_iter(
        vec![Weighted(10), Weighted(20), Weighted(30), Weighted(40)],
        (),
    );
    let mut cursor = tree.cursor::<WeightSummary>(());
    let total: WeightSummary = cursor.summary(&WeightSummary(60), Bias::Right);
    assert_eq!(total.0, 60);
    let rest: WeightSummary = cursor.summary(&WeightSummary(100), Bias::Right);
    assert_eq!(rest.0, 40);
}

#[test]
fn weighted_cursor_seek_forward_and_end() {
    let tree = SumTree::from_iter(
        vec![
            Weighted(1),
            Weighted(2),
            Weighted(3),
            Weighted(4),
            Weighted(5),
        ],
        (),
    );
    let mut cursor = tree.cursor::<WeightSummary>(());
    cursor.seek(&WeightSummary(0), Bias::Right);
    assert_eq!(cursor.end().0, 1);
    assert_eq!(cursor.item(), Some(&Weighted(1)));
    cursor.seek_forward(&WeightSummary(3), Bias::Right);
    assert_eq!(cursor.item(), Some(&Weighted(3)));
    assert_eq!(cursor.start().0, 3);
    assert_eq!(cursor.prev_item(), Some(&Weighted(2)));
    assert_eq!(cursor.next_item(), Some(&Weighted(4)));
}

#[test]
fn weighted_find_exact_cases() {
    let tree = SumTree::from_iter(vec![Weighted(10), Weighted(20), Weighted(30)], ());
    let (start, end, item) =
        tree.find_exact::<WeightSummary, _>((), &WeightSummary(30), Bias::Left);
    assert_eq!(item, Some(&Weighted(20)));
    assert_eq!(start.0, 10);
    assert_eq!(end.0, 30);
    let (start, end, item) =
        tree.find_exact::<WeightSummary, _>((), &WeightSummary(30), Bias::Right);
    assert_eq!(item, Some(&Weighted(20)));
    assert_eq!(start.0, 10);
    assert_eq!(end.0, 30);
    let (_, _, item) = tree.find_exact::<WeightSummary, _>((), &WeightSummary(15), Bias::Left);
    assert_eq!(item, None);
    let (start, end, item) =
        tree.find_exact::<WeightSummary, _>((), &WeightSummary(60), Bias::Left);
    assert_eq!(item, Some(&Weighted(30)));
    assert_eq!(start.0, 30);
    assert_eq!(end.0, 60);
    let (start, end, item) =
        tree.find_exact::<WeightSummary, _>((), &WeightSummary(60), Bias::Right);
    assert_eq!(item, None);
    assert_eq!(start.0, 60);
    assert_eq!(end.0, 60);
    let (_, _, item) = tree.find_exact::<WeightSummary, _>((), &WeightSummary(200), Bias::Left);
    assert_eq!(item, None);
}

#[test]
fn weighted_find_bias_cases() {
    let tree = SumTree::from_iter(vec![Weighted(10), Weighted(20), Weighted(30)], ());
    let (start, end, item) = tree.find::<WeightSummary, _>((), &WeightSummary(30), Bias::Left);
    assert_eq!(item, Some(&Weighted(20)));
    assert_eq!(start.0, 10);
    assert_eq!(end.0, 30);
    let (start, end, item) = tree.find::<WeightSummary, _>((), &WeightSummary(30), Bias::Right);
    assert_eq!(item, Some(&Weighted(30)));
    assert_eq!(start.0, 30);
    assert_eq!(end.0, 60);
    let (start, end, item) = tree.find::<WeightSummary, _>((), &WeightSummary(5), Bias::Left);
    assert_eq!(item, Some(&Weighted(10)));
    assert_eq!(start.0, 0);
    assert_eq!(end.0, 10);
    let (_, _, item) = tree.find::<WeightSummary, _>((), &WeightSummary(200), Bias::Left);
    assert_eq!(item, None);
}

#[test]
fn weighted_find_with_prev_cases() {
    let tree = SumTree::from_iter(
        vec![Weighted(10), Weighted(20), Weighted(30), Weighted(40)],
        (),
    );
    let (start, end, found) =
        tree.find_with_prev::<WeightSummary, _>((), &WeightSummary(30), Bias::Left);
    assert_eq!(found, Some((Some(&Weighted(10)), &Weighted(20))));
    assert_eq!(start.0, 10);
    assert_eq!(end.0, 30);
    let (_, _, found) = tree.find_with_prev::<WeightSummary, _>((), &WeightSummary(10), Bias::Left);
    assert_eq!(found, Some((None, &Weighted(10))));
    let (_, _, found) =
        tree.find_with_prev::<WeightSummary, _>((), &WeightSummary(30), Bias::Right);
    assert_eq!(found, Some((Some(&Weighted(20)), &Weighted(30))));
    let (_, _, found) =
        tree.find_with_prev::<WeightSummary, _>((), &WeightSummary(200), Bias::Left);
    assert_eq!(found, None);
}

#[test]
fn weighted_filter_cursor_selects_matching_items() {
    let tree = SumTree::from_iter(
        vec![
            Weighted(2),
            Weighted(4),
            Weighted(6),
            Weighted(8),
            Weighted(10),
        ],
        (),
    );
    let filtered: Vec<usize> = tree
        .filter::<_, WeightSummary>((), |summary| summary.0 % 4 == 0)
        .map(|item| item.0)
        .collect();
    assert_eq!(filtered, vec![4, 8]);
}

#[test]
fn weighted_filter_cursor_all_items() {
    let tree = SumTree::from_iter(
        vec![
            Weighted(1),
            Weighted(2),
            Weighted(3),
            Weighted(4),
            Weighted(5),
        ],
        (),
    );
    let collected: Vec<usize> = tree
        .filter::<_, WeightSummary>((), |_| true)
        .map(|item| item.0)
        .collect();
    assert_eq!(collected, vec![1, 2, 3, 4, 5]);
}

#[test]
fn keyed_tree_get_and_order() {
    let tree = SumTree::from_iter(
        vec![
            KeyedValue { key: 1, value: "a" },
            KeyedValue { key: 2, value: "b" },
            KeyedValue { key: 3, value: "c" },
        ],
        (),
    );
    assert_eq!(
        tree.get(&Key(1), ()),
        Some(&KeyedValue { key: 1, value: "a" })
    );
    assert_eq!(
        tree.get(&Key(2), ()),
        Some(&KeyedValue { key: 2, value: "b" })
    );
    assert_eq!(
        tree.get(&Key(3), ()),
        Some(&KeyedValue { key: 3, value: "c" })
    );
    assert_eq!(tree.get(&Key(4), ()), None);
    assert_eq!(tree.get(&Key(0), ()), None);
}

#[test]
fn keyed_tree_insert_or_replace() {
    let mut tree = SumTree::new(());
    assert_eq!(
        tree.insert_or_replace(KeyedValue { key: 2, value: "b" }, ()),
        None
    );
    assert_eq!(
        tree.insert_or_replace(KeyedValue { key: 1, value: "a" }, ()),
        None
    );
    assert_eq!(
        tree.insert_or_replace(KeyedValue { key: 3, value: "c" }, ()),
        None
    );
    assert_eq!(
        tree.insert_or_replace(KeyedValue { key: 2, value: "B" }, ()),
        Some(KeyedValue { key: 2, value: "b" })
    );
    assert_eq!(
        tree.items(()),
        vec![
            KeyedValue { key: 1, value: "a" },
            KeyedValue { key: 2, value: "B" },
            KeyedValue { key: 3, value: "c" },
        ]
    );
}

#[test]
fn keyed_tree_remove() {
    let mut tree = SumTree::from_iter(
        vec![
            KeyedValue { key: 1, value: "a" },
            KeyedValue { key: 2, value: "b" },
            KeyedValue { key: 3, value: "c" },
        ],
        (),
    );
    assert_eq!(
        tree.remove(&Key(2), ()),
        Some(KeyedValue { key: 2, value: "b" })
    );
    assert_eq!(tree.remove(&Key(2), ()), None);
    assert_eq!(tree.remove(&Key(9), ()), None);
    assert_eq!(
        tree.items(()),
        vec![
            KeyedValue { key: 1, value: "a" },
            KeyedValue { key: 3, value: "c" },
        ]
    );
}

#[test]
fn keyed_tree_edit() {
    let mut tree = SumTree::from_iter(
        vec![
            KeyedValue { key: 1, value: "a" },
            KeyedValue { key: 3, value: "c" },
        ],
        (),
    );
    let removed = tree.edit(
        vec![
            Edit::Insert(KeyedValue { key: 2, value: "b" }),
            Edit::Remove(Key(1)),
            Edit::Insert(KeyedValue { key: 4, value: "d" }),
        ],
        (),
    );
    assert_eq!(removed, vec![KeyedValue { key: 1, value: "a" }]);
    assert_eq!(
        tree.items(()),
        vec![
            KeyedValue { key: 2, value: "b" },
            KeyedValue { key: 3, value: "c" },
            KeyedValue { key: 4, value: "d" },
        ]
    );
}

#[test]
fn keyed_tree_edit_replaces_existing() {
    let mut tree = SumTree::from_iter(
        vec![
            KeyedValue { key: 1, value: "a" },
            KeyedValue { key: 2, value: "b" },
        ],
        (),
    );
    let removed = tree.edit(
        vec![
            Edit::Insert(KeyedValue { key: 2, value: "B" }),
            Edit::Insert(KeyedValue {
                key: 0,
                value: "zero",
            }),
        ],
        (),
    );
    assert_eq!(removed, vec![KeyedValue { key: 2, value: "b" }]);
    assert_eq!(
        tree.items(()),
        vec![
            KeyedValue {
                key: 0,
                value: "zero"
            },
            KeyedValue { key: 1, value: "a" },
            KeyedValue { key: 2, value: "B" },
        ]
    );
}

#[test]
fn keyed_tree_empty_edit_is_noop() {
    let mut tree = SumTree::from_iter(vec![KeyedValue { key: 1, value: "a" }], ());
    let before = tree.clone();
    let removed = tree.edit(Vec::new(), ());
    assert!(removed.is_empty());
    assert_eq!(tree, before);
}

#[test]
fn u8_tree_operations() {
    let mut tree = SumTree::<u8>::default();
    tree.extend(0..10u8, ());
    assert_eq!(tree.items(()), (0..10).collect::<Vec<u8>>());
    assert_eq!(tree.first(), Some(&0));
    assert_eq!(tree.last(), Some(&9));
    assert_eq!(tree.get(&5, ()), Some(&5));
    assert_eq!(tree.get(&20, ()), None);
    let mut cloned = tree.clone();
    assert_eq!(cloned.insert_or_replace(4, ()), Some(4));
    assert_eq!(cloned.get(&4, ()), Some(&4));
    assert_eq!(cloned.remove(&4, ()), Some(4));
    assert_eq!(cloned.get(&4, ()), None);
    assert_eq!(cloned.remove(&4, ()), None);
    assert_eq!(tree.items(()).len(), 10);
}

#[test]
fn u8_tree_builders_and_equality() {
    let from_iter = SumTree::from_iter(1..=20u8, ());
    let mut built = SumTree::new(());
    for value in 1..=20u8 {
        built.push(value, ());
    }
    assert_eq!(from_iter, built);
    let from_par = SumTree::from_par_iter((1..=20u8).collect::<Vec<_>>().into_par_iter(), ());
    assert_eq!(from_iter, from_par);
    assert_eq!(from_iter.items(()).len(), 20);
    assert_eq!(
        from_iter.iter().copied().collect::<Vec<u8>>(),
        (1..=20).collect::<Vec<u8>>()
    );
}

#[test]
fn u8_tree_debug_and_last_summary() {
    let tree = SumTree::from_iter(vec![1u8, 2, 3], ());
    assert!(format!("{tree:?}").contains("SumTree"));
    let empty = SumTree::<u8>::default();
    assert!(empty.first().is_none());
}

#[test]
fn tree_map_default_and_ordered_entries() {
    let map: TreeMap<i32, &str> = TreeMap::default();
    assert!(map.is_empty());
    assert_eq!(map.iter().count(), 0);
    assert_eq!(map.first(), None);
    assert_eq!(map.last(), None);
    assert_eq!(map.get(&1), None);
    assert!(!map.contains_key(&1));
    let map = TreeMap::from_ordered_entries(vec![(1, "a"), (2, "b"), (3, "c")]);
    assert!(!map.is_empty());
    assert_eq!(map.first(), Some((&1, &"a")));
    assert_eq!(map.last(), Some((&3, &"c")));
    assert_eq!(
        map.values().copied().collect::<Vec<_>>(),
        vec!["a", "b", "c"]
    );
}

#[test]
fn tree_map_insert_get_and_replace() {
    let mut map = TreeMap::default();
    map.insert(2, "b");
    map.insert(1, "a");
    map.insert(3, "c");
    assert_eq!(map.get(&1), Some(&"a"));
    assert_eq!(map.get(&2), Some(&"b"));
    assert_eq!(map.get(&3), Some(&"c"));
    assert_eq!(map.get(&4), None);
    assert_eq!(map.insert_or_replace(2, "B"), Some("b"));
    assert_eq!(map.get(&2), Some(&"B"));
    assert_eq!(map.insert_or_replace(4, "d"), None);
    assert_eq!(map.last(), Some((&4, &"d")));
    map.insert(1, "A");
    assert_eq!(map.get(&1), Some(&"A"));
}

#[test]
fn tree_map_extend_and_insert_tree() {
    let mut map = TreeMap::default();
    map.extend(vec![(2, "b"), (3, "c")]);
    let mut other = TreeMap::default();
    other.insert(1, "a");
    other.insert(3, "C");
    map.insert_tree(other);
    assert_eq!(
        map.iter().map(|(k, v)| (*k, *v)).collect::<Vec<_>>(),
        vec![(1, "a"), (2, "b"), (3, "C")]
    );
}

#[test]
fn tree_map_remove_and_remove_range() {
    let mut map =
        TreeMap::from_ordered_entries(vec![(1, "a"), (2, "b"), (3, "c"), (4, "d"), (5, "e")]);
    assert_eq!(map.remove(&3), Some("c"));
    assert_eq!(map.remove(&3), None);
    assert_eq!(map.remove(&99), None);
    assert_eq!(keys_of(&map), vec![1, 2, 4, 5]);
    map.remove_range(&2, &5);
    assert_eq!(keys_of(&map), vec![1, 5]);
    map.remove_range(&0, &1);
    assert_eq!(keys_of(&map), vec![1, 5]);
    map.remove_range(&5, &10);
    assert_eq!(keys_of(&map), vec![1]);
}

#[test]
fn tree_map_closest_cases() {
    let mut map = TreeMap::default();
    for key in [10, 20, 30] {
        map.insert(key, key * 2);
    }
    assert_eq!(map.closest(&5), None);
    assert_eq!(map.closest(&10), Some((&10, &20)));
    assert_eq!(map.closest(&25), Some((&20, &40)));
    assert_eq!(map.closest(&30), Some((&30, &60)));
    assert_eq!(map.closest(&100), Some((&30, &60)));
}

#[test]
fn tree_map_iter_from_cases() {
    let map = TreeMap::from_ordered_entries(vec![(1, "a"), (3, "c"), (5, "e"), (7, "g")]);
    assert_eq!(
        map.iter_from(&3).map(|(k, _)| *k).collect::<Vec<_>>(),
        vec![3, 5, 7]
    );
    assert_eq!(
        map.iter_from(&0).map(|(k, _)| *k).collect::<Vec<_>>(),
        vec![1, 3, 5, 7]
    );
    assert_eq!(
        map.iter_from(&4).map(|(k, _)| *k).collect::<Vec<_>>(),
        vec![5, 7]
    );
    assert_eq!(
        map.iter_from(&8).map(|(k, _)| *k).collect::<Vec<_>>(),
        Vec::<i32>::new()
    );
}

#[test]
fn tree_map_update_cases() {
    let mut map = TreeMap::from_ordered_entries(vec![(1, 10), (2, 20)]);
    let result = map.update(&1, |value| {
        *value += 5;
        *value * 2
    });
    assert_eq!(result, Some(30));
    assert_eq!(map.get(&1), Some(&15));
    let missing = map.update(&9, |value| {
        *value += 1;
        *value
    });
    assert_eq!(missing, None);
    assert!(map.get(&9).is_none());
}

#[test]
fn tree_map_retain_and_clear() {
    let mut map = TreeMap::default();
    for key in 0..10 {
        map.insert(key, key * key);
    }
    map.retain(|key, value| *key % 2 == 0 && *value < 50);
    assert_eq!(keys_of(&map), vec![0, 2, 4, 6]);
    map.clear();
    assert!(map.is_empty());
    assert_eq!(map.iter().count(), 0);
    assert_eq!(map.first(), None);
    assert_eq!(map.last(), None);
}

#[test]
fn tree_map_debug_and_clone() {
    let map = TreeMap::from_ordered_entries(vec![(1, "a"), (2, "b")]);
    let cloned = map.clone();
    assert_eq!(map, cloned);
    let debug = format!("{map:?}");
    assert!(debug.contains('1'));
    assert!(debug.contains('a'));
    assert!(debug.contains('b'));
}

#[test]
fn tree_map_large_ordering_and_removal() {
    let mut map = TreeMap::default();
    for key in (0..100).rev() {
        map.insert(key, key * 10);
    }
    assert_eq!(map.iter().count(), 100);
    assert_eq!(
        map.iter().map(|(k, _)| *k).collect::<Vec<_>>(),
        (0..100).collect::<Vec<_>>()
    );
    for key in (0..100).step_by(2) {
        assert_eq!(map.remove(&key), Some(key * 10));
    }
    assert_eq!(map.iter().count(), 50);
    assert_eq!(map.first(), Some((&1, &10)));
    assert_eq!(map.last(), Some((&99, &990)));
}

#[test]
fn tree_set_operations() {
    let mut set: TreeSet<i32> = TreeSet::default();
    assert!(set.is_empty());
    assert!(!set.contains(&1));
    assert!(!set.remove(&1));
    set.insert(3);
    set.insert(1);
    set.insert(2);
    assert!(!set.is_empty());
    assert!(set.contains(&2));
    assert_eq!(set.iter().copied().collect::<Vec<_>>(), vec![1, 2, 3]);
    assert!(set.remove(&2));
    assert!(!set.contains(&2));
    assert_eq!(set.iter().copied().collect::<Vec<_>>(), vec![1, 3]);
}

#[test]
fn tree_set_from_ordered_and_extend() {
    let mut set = TreeSet::from_ordered_entries(vec![1, 3, 5]);
    assert!(set.contains(&3));
    set.extend(vec![2, 4, 6]);
    assert_eq!(
        set.iter().copied().collect::<Vec<_>>(),
        vec![1, 2, 3, 4, 5, 6]
    );
    assert_eq!(
        set.iter_from(&4).copied().collect::<Vec<_>>(),
        vec![4, 5, 6]
    );
    assert_eq!(
        set.iter_from(&0).copied().collect::<Vec<_>>(),
        vec![1, 2, 3, 4, 5, 6]
    );
    assert_eq!(set.iter_from(&10).count(), 0);
    set.insert(4);
    assert_eq!(set.iter().count(), 6);
}

#[test]
fn bias_invert_and_ordering() {
    assert_eq!(Bias::Left.invert(), Bias::Right);
    assert_eq!(Bias::Right.invert(), Bias::Left);
    assert_eq!(Bias::default(), Bias::Left);
    assert!(Bias::Left < Bias::Right);
}

#[test]
fn dimensions_extent_and_zero() {
    let dimensions = Dimensions(WeightSummary(1), Key(2), ());
    assert_eq!(dimensions.0.0, 1);
    assert_eq!(dimensions.1, Key(2));
    let mut dimensions =
        <Dimensions<WeightSummary, WeightSummary> as Dimension<'static, WeightSummary>>::zero(());
    let summary = WeightSummary(5);
    dimensions.add_summary(&summary, ());
    assert_eq!(dimensions.0.0, 5);
    assert_eq!(dimensions.1.0, 5);
    let zero = <Dimensions<WeightSummary, WeightSummary, WeightSummary> as Dimension<
        'static,
        WeightSummary,
    >>::zero(());
    assert_eq!(
        zero,
        Dimensions(WeightSummary(0), WeightSummary(0), WeightSummary(0))
    );
}

#[test]
fn seek_target_ordering_for_dimension() {
    let left = WeightSummary(1);
    let right = WeightSummary(2);
    assert_eq!(Ord::cmp(&left, &right), Ordering::Less);
    assert_eq!(Ord::cmp(&right, &right), Ordering::Equal);
}

fn keys_of<V: Clone>(map: &TreeMap<i32, V>) -> Vec<i32> {
    map.iter().map(|(key, _)| *key).collect()
}
