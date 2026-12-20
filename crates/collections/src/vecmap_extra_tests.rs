use std::{any::TypeId, cell::Cell, rc::Rc};

use crate::vecmap::{Entry, EntryRef, VecMap};

macro_rules! vecmap_insert_case {
    ($name:ident, [$(($key:expr, $value:expr)),*]) => {
        #[test]
        fn $name() {
            let mut map: VecMap<i32, i32> = VecMap::new();
            for (key, value) in [$(($key, $value)),*] {
                let inserted = map.entry(key).or_insert(value);
                assert_eq!(*inserted, value);
            }
            let entries: Vec<_> = map.iter().map(|(key, value)| (*key, *value)).collect();
            assert_eq!(entries, vec![$(($key, $value)),*]);
        }
    };
}

macro_rules! vecmap_overwrite_case {
    ($name:ident, initial: [$(($ik:expr, $iv:expr)),*], update: $key:expr => $new_value:expr) => {
        #[test]
        fn $name() {
            let mut map: VecMap<i32, i32> = VecMap::new();
            for (key, value) in [$(($ik, $iv)),*] {
                map.entry(key).or_insert(value);
            }
            let value = map.entry($key).or_insert($new_value);
            *value += 1;
            let mut expected: Vec<(i32, i32)> = vec![$(($ik, $iv)),*];
            let mut found = false;
            for (key, value) in &mut expected {
                if *key == $key {
                    *value += 1;
                    found = true;
                }
            }
            if !found {
                expected.push(($key, $new_value + 1));
            }
            let entries: Vec<_> = map.iter().map(|(key, value)| (*key, *value)).collect();
            assert_eq!(entries, expected);
        }
    };
}

macro_rules! vecmap_default_case {
    ($name:ident, key: $key:expr, insert_with: $insert:expr) => {
        #[test]
        fn $name() {
            let mut map: VecMap<i32, i32> = VecMap::default();
            map.entry($key).or_insert_with(|| $insert);
            let expected_key = $key;
            let expected_value = $insert;
            assert_eq!(
                map.iter().collect::<Vec<_>>(),
                vec![(&expected_key, &expected_value)]
            );
        }
    };
}

#[test]
fn vecmap_new_is_empty() {
    let map: VecMap<i32, i32> = VecMap::new();
    assert_eq!(map.iter().count(), 0);
}

#[test]
fn vecmap_default_is_empty() {
    let map: VecMap<String, Vec<u8>> = VecMap::default();
    assert_eq!(map.iter().count(), 0);
}

#[test]
fn vecmap_single_entry() {
    let mut map: VecMap<i32, i32> = VecMap::new();
    assert_eq!(*map.entry(1).or_insert(10), 10);
    assert_eq!(map.iter().collect::<Vec<_>>(), vec![(&1, &10)]);
}

#[test]
fn vecmap_or_insert_keeps_existing_value() {
    let mut map: VecMap<i32, i32> = VecMap::new();
    map.entry(1).or_insert(10);
    let value = map.entry(1).or_insert(99);
    assert_eq!(*value, 10);
    assert_eq!(map.iter().count(), 1);
}

#[test]
fn vecmap_or_insert_with_key_builds_value() {
    let mut map: VecMap<i32, i32> = VecMap::new();
    map.entry(7).or_insert_with_key(|key| key * 2);
    assert_eq!(map.iter().collect::<Vec<_>>(), vec![(&7, &14)]);
}

#[test]
fn vecmap_or_insert_with_key_not_called_for_existing() {
    let mut map: VecMap<i32, i32> = VecMap::new();
    map.entry(7).or_insert(1);
    map.entry(7)
        .or_insert_with_key(|_| panic!("must not be called"));
    assert_eq!(map.iter().collect::<Vec<_>>(), vec![(&7, &1)]);
}

#[test]
fn vecmap_or_insert_with_not_called_for_existing() {
    let mut map: VecMap<i32, i32> = VecMap::new();
    map.entry(1).or_insert(2);
    map.entry(1).or_insert_with(|| panic!("must not be called"));
    assert_eq!(map.iter().collect::<Vec<_>>(), vec![(&1, &2)]);
}

#[test]
fn vecmap_or_insert_default_value() {
    let mut map: VecMap<&str, Vec<i32>> = VecMap::new();
    map.entry("a").or_insert_default();
    assert_eq!(map.iter().collect::<Vec<_>>(), vec![(&"a", &Vec::new())]);
}

#[test]
fn vecmap_entry_key_reports_key() {
    let mut map: VecMap<String, i32> = VecMap::new();
    assert_eq!(map.entry(String::from("a")).key(), "a");
    map.entry(String::from("a")).or_insert(1);
    assert_eq!(map.entry(String::from("a")).key(), "a");
}

#[test]
fn vecmap_entry_matches_occupied_and_vacant() {
    let mut map: VecMap<i32, i32> = VecMap::new();
    assert!(matches!(map.entry(1), Entry::Vacant(_)));
    map.entry(1).or_insert(2);
    assert!(matches!(map.entry(1), Entry::Occupied(_)));
}

#[test]
fn vecmap_entry_ref_matches_occupied_and_vacant() {
    let mut map: VecMap<String, i32> = VecMap::new();
    let key = String::from("a");
    assert!(matches!(map.entry_ref(&key), EntryRef::Vacant(_)));
    map.entry_ref(&key).or_insert(2);
    assert!(matches!(map.entry_ref(&key), EntryRef::Occupied(_)));
}

#[test]
fn vecmap_entry_ref_key_reports_key() {
    let mut map: VecMap<String, i32> = VecMap::new();
    let key = String::from("alpha");
    assert_eq!(*map.entry_ref(&key).key(), key);
    map.entry_ref(&key).or_insert(1);
    assert_eq!(*map.entry_ref(&key).key(), key);
}

#[test]
fn vecmap_entry_ref_or_insert_keeps_existing() {
    let mut map: VecMap<String, i32> = VecMap::new();
    let key = String::from("k");
    map.entry_ref(&key).or_insert(1);
    let value = map.entry_ref(&key).or_insert(99);
    assert_eq!(*value, 1);
    assert_eq!(map.iter().count(), 1);
}

#[test]
fn vecmap_entry_ref_or_insert_with_key() {
    let mut map: VecMap<String, String> = VecMap::new();
    let key = String::from("abc");
    let value = map.entry_ref(&key).or_insert_with_key(|k| k.to_uppercase());
    assert_eq!(value, "ABC");
    assert_eq!(
        map.iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect::<Vec<_>>(),
        vec![("abc", "ABC")]
    );
}

#[test]
fn vecmap_entry_ref_or_insert_with_not_called_when_occupied() {
    let mut map: VecMap<String, i32> = VecMap::new();
    let key = String::from("k");
    map.entry_ref(&key).or_insert(1);
    map.entry_ref(&key)
        .or_insert_with(|| panic!("must not be called"));
    assert_eq!(map.iter().count(), 1);
}

#[test]
fn vecmap_entry_ref_or_insert_default() {
    let mut map: VecMap<String, i32> = VecMap::new();
    let key = String::from("k");
    map.entry_ref(&key).or_insert_default();
    assert_eq!(map.iter().collect::<Vec<_>>(), vec![(&key, &0)]);
}

#[derive(PartialEq, Eq)]
struct CountingKey {
    name: String,
    clones: Rc<Cell<usize>>,
}

impl Clone for CountingKey {
    fn clone(&self) -> Self {
        self.clones.set(self.clones.get() + 1);
        Self {
            name: self.name.clone(),
            clones: self.clones.clone(),
        }
    }
}

#[test]
fn vecmap_entry_ref_no_clone_for_occupied() {
    let clones = Rc::new(Cell::new(0));
    let key = CountingKey {
        name: String::from("x"),
        clones: clones.clone(),
    };
    let mut map: VecMap<CountingKey, i32> = VecMap::new();
    map.entry_ref(&key).or_insert(1);
    assert_eq!(clones.get(), 1);
    map.entry_ref(&key).or_insert(2);
    assert_eq!(clones.get(), 1);
}

#[test]
fn vecmap_entry_ref_clones_once_on_vacant() {
    let clones = Rc::new(Cell::new(0));
    let key = CountingKey {
        name: String::from("x"),
        clones: clones.clone(),
    };
    let mut map: VecMap<CountingKey, i32> = VecMap::new();
    map.entry_ref(&key).or_insert_with_key(|_| 5);
    assert_eq!(clones.get(), 1);
    assert_eq!(map.iter().count(), 1);
}

#[test]
fn vecmap_entry_ref_with_key_observes_original_key() {
    let mut map: VecMap<String, usize> = VecMap::new();
    let key = String::from("hello");
    map.entry_ref(&key).or_insert_with_key(|k| k.len());
    assert_eq!(map.iter().next().unwrap().1, &5);
}

vecmap_insert_case!(vecmap_order_single, [(1, 1)]);
vecmap_insert_case!(vecmap_order_two, [(1, 1), (2, 2)]);
vecmap_insert_case!(vecmap_order_reverse, [(3, 30), (2, 20), (1, 10)]);
vecmap_insert_case!(
    vecmap_order_values,
    [(10, 100), (20, 200), (30, 300), (40, 400)]
);
vecmap_insert_case!(vecmap_order_zeros, [(0, 0), (1, 1), (2, 2)]);
vecmap_insert_case!(vecmap_order_negative, [(-2, -20), (-1, -10), (0, 0)]);
vecmap_insert_case!(vecmap_order_large_ints, [(1, 2147483647), (2, -2147483648)]);
vecmap_insert_case!(
    vecmap_order_mixed_values,
    [(5, 1), (4, 2), (3, 3), (2, 4), (1, 5)]
);
vecmap_insert_case!(vecmap_order_one_hundred, [(100, 1), (10, 2), (1, 3)]);
vecmap_insert_case!(vecmap_order_same_values, [(1, 9), (2, 9), (3, 9)]);
vecmap_insert_case!(vecmap_order_keys_7, [(7, 70), (14, 140), (21, 210)]);
vecmap_insert_case!(vecmap_order_keys_8, [(8, 0), (16, 16)]);
vecmap_insert_case!(vecmap_order_keys_9, [(9, 81), (18, 162), (27, 243)]);
vecmap_insert_case!(vecmap_order_keys_10, [(11, 1), (12, 4), (13, 9)]);
vecmap_insert_case!(vecmap_order_keys_11, [(101, 1), (102, 2), (103, 3)]);
vecmap_insert_case!(vecmap_order_keys_12, [(0, 10), (-5, 20), (5, 30)]);
vecmap_insert_case!(vecmap_order_keys_13, [(42, 24), (43, 34)]);
vecmap_insert_case!(vecmap_order_keys_14, [(1, 10), (3, 30), (5, 50)]);
vecmap_insert_case!(vecmap_order_keys_15, [(2, 20), (4, 40), (6, 60), (8, 80)]);
vecmap_insert_case!(vecmap_order_keys_16, [(99, 1), (98, 2), (97, 3)]);

vecmap_overwrite_case!(vecmap_update_first, initial: [(1, 10), (2, 20)], update: 1 => 5);
vecmap_overwrite_case!(vecmap_update_middle, initial: [(1, 1), (2, 2), (3, 3)], update: 2 => 20);
vecmap_overwrite_case!(vecmap_update_last, initial: [(1, 1), (2, 2), (3, 3)], update: 3 => 30);
vecmap_overwrite_case!(vecmap_update_missing, initial: [(1, 1), (2, 2)], update: 3 => 30);

vecmap_default_case!(vecmap_default_single, key: 5, insert_with: 10);
vecmap_default_case!(vecmap_default_zero, key: 0, insert_with: 0);
vecmap_default_case!(vecmap_default_negative, key: -3, insert_with: -6);

#[test]
fn vecmap_unicode_string_keys_order() {
    let mut map: VecMap<String, String> = VecMap::new();
    for key in ["über", "café", "日本", "alpha"] {
        map.entry(key.to_string())
            .or_insert_with(|| key.chars().rev().collect());
    }
    let entries: Vec<_> = map.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    assert_eq!(
        entries,
        vec![
            ("über", "rebü"),
            ("café", "éfac"),
            ("日本", "本日"),
            ("alpha", "ahpla"),
        ]
    );
}

#[test]
fn vecmap_entry_ref_string_keys_order() {
    let mut map: VecMap<String, i32> = VecMap::new();
    let keys: Vec<String> = ["b", "a", "c"].iter().map(|s| s.to_string()).collect();
    for (index, key) in keys.iter().enumerate() {
        map.entry_ref(key).or_insert(index as i32);
    }
    let entries: Vec<_> = map.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    assert_eq!(entries, vec![("b", 0), ("a", 1), ("c", 2)]);
    for key in &keys {
        map.entry_ref(key)
            .or_insert_with(|| panic!("must not overwrite"));
    }
}

#[test]
fn vecmap_iter_returns_live_references() {
    let mut map: VecMap<i32, i32> = VecMap::new();
    for index in 0..5 {
        map.entry(index).or_insert(index * 10);
    }
    for (key, value) in map.iter() {
        assert_eq!(*value, *key * 10);
    }
}

#[test]
fn vecmap_entry_mutation_after_lookup() {
    let mut map: VecMap<&str, Vec<i32>> = VecMap::new();
    map.entry("a").or_insert(vec![1]);
    map.entry("a").or_insert(vec![2]).push(3);
    assert_eq!(map.iter().next().unwrap().1, &vec![1, 3]);
}

#[test]
fn vecmap_or_insert_zero_value_still_counts() {
    let mut map: VecMap<i32, i32> = VecMap::new();
    assert_eq!(*map.entry(0).or_insert(0), 0);
    assert_eq!(map.iter().count(), 1);
}

#[test]
fn fx_hash_map_basic_operations() {
    let mut map: crate::HashMap<String, i32> = crate::HashMap::default();
    map.insert(String::from("a"), 1);
    map.insert(String::from("b"), 2);
    assert_eq!(map.get("a"), Some(&1));
    assert_eq!(map.len(), 2);
    assert_eq!(map.remove("a"), Some(1));
    assert!(!map.contains_key("a"));
}

#[test]
fn fx_hash_set_basic_operations() {
    let mut set: crate::HashSet<&str> = crate::HashSet::default();
    assert!(set.insert("a"));
    assert!(!set.insert("a"));
    assert!(set.contains("a"));
    assert_eq!(set.len(), 1);
    assert!(set.remove("a"));
    assert!(set.is_empty());
}

#[test]
fn index_map_preserves_insertion_order() {
    let mut map: crate::IndexMap<&str, i32> = crate::IndexMap::default();
    map.insert("z", 1);
    map.insert("a", 2);
    map.insert("m", 3);
    assert_eq!(
        map.iter().map(|(k, v)| (*k, *v)).collect::<Vec<_>>(),
        vec![("z", 1), ("a", 2), ("m", 3)]
    );
    assert_eq!(map.get_index(0), Some((&"z", &1)));
    map.insert("a", 20);
    assert_eq!(map.get("a"), Some(&20));
    assert_eq!(map.len(), 3);
    assert_eq!(map.shift_remove("z"), Some(1));
    assert_eq!(map.keys().copied().collect::<Vec<_>>(), vec!["a", "m"]);
}

#[test]
fn index_set_preserves_insertion_order() {
    let mut set: crate::IndexSet<i32> = crate::IndexSet::default();
    assert!(set.insert(30));
    assert!(set.insert(10));
    assert!(set.insert(20));
    assert!(!set.insert(10));
    assert_eq!(set.iter().copied().collect::<Vec<_>>(), vec![30, 10, 20]);
    assert_eq!(set.get_index_of(&10), Some(1));
    assert!(set.swap_remove(&10));
    assert_eq!(set.len(), 2);
}

#[test]
fn reexported_std_collections_work() {
    let mut map: crate::BTreeMap<i32, i32> = crate::BTreeMap::new();
    map.insert(3, 30);
    map.insert(1, 10);
    map.insert(2, 20);
    assert_eq!(map.keys().copied().collect::<Vec<_>>(), vec![1, 2, 3]);
    let mut queue = crate::VecDeque::new();
    queue.push_back(1);
    queue.push_front(0);
    assert_eq!(queue.pop_front(), Some(0));
    let mut stack = crate::BinaryHeap::new();
    stack.push(1);
    stack.push(5);
    stack.push(3);
    assert_eq!(stack.pop(), Some(5));
}

#[test]
fn type_id_hash_map_operations() {
    let mut map: crate::TypeIdHashMap<i32> = crate::TypeIdHashMap::default();
    let u8_id = TypeId::of::<u8>();
    let u16_id = TypeId::of::<u16>();
    map.insert(u8_id, 1);
    map.insert(u16_id, 2);
    assert_eq!(map.get(&u8_id), Some(&1));
    assert_eq!(map.get(&u16_id), Some(&2));
    assert_eq!(map.len(), 2);
    map.insert(u8_id, 10);
    assert_eq!(map.get(&u8_id), Some(&10));
    assert_eq!(map.remove(&u8_id), Some(10));
    assert_eq!(map.len(), 1);
}

#[test]
fn type_id_hash_set_operations() {
    let mut set: crate::TypeIdHashSet = crate::TypeIdHashSet::default();
    let u8_id = TypeId::of::<u8>();
    let u16_id = TypeId::of::<u16>();
    assert!(set.insert(u8_id));
    assert!(!set.insert(u8_id));
    assert!(set.insert(u16_id));
    assert!(set.contains(&u8_id));
    assert_eq!(set.len(), 2);
    assert!(set.remove(&u8_id));
    assert!(!set.contains(&u8_id));
}
