use super::*;

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Total(usize);

impl ContextLessSummary for Total {
    fn zero() -> Self {
        Total(0)
    }

    fn add_summary(&mut self, other: &Self) {
        self.0 += other.0;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Weighted(usize);

impl Item for Weighted {
    type Summary = Total;

    fn summary(&self, _cx: ()) -> Self::Summary {
        Total(self.0)
    }
}

fn weighted(values: &[usize]) -> SumTree<Weighted> {
    SumTree::from_iter(values.iter().copied().map(Weighted), ())
}

#[test]
fn find_returns_the_item_at_a_position_and_where_it_starts_and_ends() {
    let tree = weighted(&[10, 20, 30]);
    let cases = [
        (5, Bias::Left, Some(10), 0, 10),
        (30, Bias::Left, Some(20), 10, 30),
        (30, Bias::Right, Some(30), 30, 60),
        (200, Bias::Left, None, 60, 60),
    ];
    for (position, bias, item, start, end) in cases {
        let found = tree.find::<Total, _>((), &Total(position), bias);
        assert_eq!(
            found,
            (Total(start), Total(end), item.map(Weighted).as_ref()),
            "{position} {bias:?}"
        );
    }
}

#[test]
fn find_exact_returns_only_an_item_that_ends_at_the_position() {
    let tree = weighted(&[10, 20, 30]);
    let cases = [
        (30, Bias::Left, Some(20)),
        (30, Bias::Right, Some(20)),
        (15, Bias::Left, None),
        (60, Bias::Left, Some(30)),
        (60, Bias::Right, None),
        (200, Bias::Left, None),
    ];
    for (position, bias, item) in cases {
        let (_, _, found) = tree.find_exact::<Total, _>((), &Total(position), bias);
        assert_eq!(found, item.map(Weighted).as_ref(), "{position} {bias:?}");
    }
}

#[test]
fn find_with_prev_also_returns_the_item_before() {
    let tree = weighted(&[10, 20, 30, 40]);
    let cases = [
        (10, Bias::Left, Some((None, 10))),
        (30, Bias::Left, Some((Some(10), 20))),
        (30, Bias::Right, Some((Some(20), 30))),
        (200, Bias::Left, None),
    ];
    for (position, bias, items) in cases {
        let (_, _, found) = tree.find_with_prev::<Total, _>((), &Total(position), bias);
        let found = found.map(|(previous, item)| (previous.map(|previous| previous.0), item.0));
        assert_eq!(found, items, "{position} {bias:?}");
    }
}

#[test]
fn changing_the_first_or_last_item_updates_the_summary() {
    let mut tree = weighted(&[1, 2, 3, 4, 5, 6, 7, 8, 9]);
    tree.update_first(|item| item.0 = 100, ());
    tree.update_last(|item| item.0 = 200, ());
    assert_eq!(tree.summary(), &Total(100 + 35 + 200));

    let mut empty = weighted(&[]);
    empty.update_first(|item| item.0 = 99, ());
    empty.update_last(|item| item.0 = 99, ());
    assert!(empty.is_empty());
}

#[test]
fn keyed_items_stay_ordered_when_inserted_replaced_and_removed() {
    let mut tree = SumTree::<u8>::default();
    for item in [2, 1, 3] {
        assert_eq!(tree.insert_or_replace(item, ()), None);
    }
    assert_eq!(tree.insert_or_replace(2, ()), Some(2));
    assert_eq!(tree.items(()), [1, 2, 3]);
    assert_eq!(tree.get(&2, ()), Some(&2));
    assert_eq!(tree.remove(&2, ()), Some(2));
    assert_eq!(tree.remove(&2, ()), None);
    assert_eq!(tree.get(&2, ()), None);

    let removed = tree.edit(
        vec![
            Edit::Insert(4),
            Edit::Remove(1),
            Edit::Insert(3),
            Edit::Insert(0),
        ],
        (),
    );
    assert_eq!(removed, [1, 3]);
    assert_eq!(tree.items(()), [0, 3, 4]);
}

#[test]
fn a_tree_map_reports_the_values_it_replaces_and_changes() {
    let mut map = TreeMap::default();
    assert_eq!(map.insert_or_replace(1, 10), None);
    assert_eq!(map.insert_or_replace(1, 15), Some(10));
    assert_eq!(
        map.update(&1, |value| {
            *value += 5;
            *value * 2
        }),
        Some(40)
    );
    assert_eq!(map.update(&9, |value| *value), None);
    assert_eq!(map.remove(&1), Some(20));
    assert_eq!(map.remove(&1), None);

    let mut set = TreeSet::from_ordered_entries(vec![1, 3, 5]);
    set.extend([4, 2, 3]);
    assert_eq!(set.iter_from(&3).copied().collect::<Vec<_>>(), [3, 4, 5]);
    assert!(set.remove(&3));
    assert!(!set.remove(&3));
    assert!(!set.contains(&3));
}
