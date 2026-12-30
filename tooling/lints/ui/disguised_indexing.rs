// Tests for the `disguised_indexing` lint.

#![allow(unused, clippy::all)]

extern crate gpui;

use gpui::serde_json::Value;
use std::cell::{Cell, OnceCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, LinkedList, VecDeque};
use std::ops::{Deref, Index, IndexMut, Range};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

fn main() {}

/// Dereferences to `str`, like `gpui::SharedString`.
struct SharedText(Arc<str>);

impl Deref for SharedText {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

/// Has its own `Index` and `get`, like `IndexMap`.
struct Table(Vec<u32>);

impl Table {
    fn get(&self, row: usize) -> Option<&u32> {
        self.0.get(row)
    }

    fn get_index(&self, row: usize) -> Option<(usize, &u32)> {
        self.0.get(row).map(|value| (row, value))
    }
}

impl Index<usize> for Table {
    type Output = u32;

    fn index(&self, row: usize) -> &u32 {
        self.0.get(row).unwrap_or(&0)
    }
}

impl IndexMut<usize> for Table {
    fn index_mut(&mut self, row: usize) -> &mut u32 {
        &mut self.0[row]
    }
}

/// The trait of anyhow with these methods.
trait Context<T> {
    fn context(self, message: &str) -> Result<T, String>;
    fn with_context(self, message: impl FnOnce() -> &'static str) -> Result<T, String>;
}

impl<T> Context<T> for Option<T> {
    fn context(self, message: &str) -> Result<T, String> {
        self.ok_or_else(|| message.to_string())
    }

    fn with_context(self, message: impl FnOnce() -> &'static str) -> Result<T, String> {
        self.ok_or_else(|| message().to_string())
    }
}

// ==================== SHOULD FIRE ====================

// ---------- `expect` and `unwrap` on a lookup ----------

fn text(text: &str, owned: String, shared: SharedText, arc: Arc<str>, range: Range<usize>) {
    text.get(1..3).expect("ascii");
    owned
        .get(range.clone())
        .expect("computed from the same text");
    shared
        .get(range.clone())
        .expect("computed from the same text");
    arc.get(range).expect("computed from the same text");
    text.split_at_checked(3).expect("ascii");
    text.as_bytes().first().expect("not empty");
}

fn slices(items: &mut [u32], array: &mut [u32; 4], index: usize) {
    items.get(index).expect("in bounds");
    items.get(1..index).expect("in bounds");
    items.first().expect("not empty");
    items.last().expect("not empty");
    items.split_first().expect("not empty");
    items.split_last().expect("not empty");
    items.split_at_checked(index).expect("in bounds");
    *items.get_mut(index).expect("in bounds") = 1;
    *items.first_mut().expect("not empty") = 1;
    *items.last_mut().expect("not empty") = 1;
    *items.split_first_mut().expect("not empty").0 = 1;
    *items.split_last_mut().expect("not empty").0 = 1;
    items.split_at_mut_checked(index).expect("in bounds");
    items
        .get_disjoint_mut([0, index])
        .expect("different and in bounds");
    items.first_chunk::<2>().expect("two items");
    array.get(index).expect("in bounds");
}

fn collections(
    list: &Vec<u32>,
    mut queue: VecDeque<u32>,
    mut hash_map: HashMap<String, u32>,
    mut btree_map: BTreeMap<String, u32>,
    hash_set: Arc<HashSet<String>>,
    btree_set: &BTreeSet<String>,
    linked: LinkedList<u32>,
    table: &Table,
    key: &str,
) {
    list.get(0).expect("not empty");
    queue.get(0).expect("not empty");
    queue.front().expect("not empty");
    queue.back().expect("not empty");
    *queue.front_mut().expect("not empty") = 1;
    *queue.back_mut().expect("not empty") = 1;
    hash_map.get(key).expect("inserted before");
    hash_map.get_key_value(key).expect("inserted before");
    *hash_map.get_mut(key).expect("inserted before") = 1;
    btree_map.get(key).expect("inserted before");
    btree_map.first_key_value().expect("not empty");
    btree_map.last_key_value().expect("not empty");
    hash_set.get(key).expect("inserted before");
    btree_set.first().expect("not empty");
    linked.front().expect("not empty");
    table.get(0).expect("not empty");
    table.get_index(0).expect("not empty");
}

// ---------- Other ways to panic without the element ----------

fn closures(items: &[u32]) {
    items.get(0).unwrap_or_else(|| panic!("empty"));
    items.get(0).unwrap_or_else(|| {
        println!("no items");
        unreachable!("empty")
    });
    items.get(0).map_or_else(|| unimplemented!(), |item| *item);
    items
        .get(0)
        .ok_or("empty")
        .unwrap_or_else(|error| panic!("{error}"));
}

fn let_else(items: &[u32], text: &str) {
    let Some(first) = items.first() else {
        panic!("empty");
    };
    let Some(second) = items.get(1) else {
        unreachable!()
    };
    let Some(third) = items.get(2) else {
        println!("only two items");
        unimplemented!("three items")
    };
    let Ok(start) = text.get(..3).ok_or("too short") else {
        assert!(false, "too short");
        return;
    };
    let (Some(first), Some(second)) = (items.first(), items.get(1)) else {
        panic!("fewer than two items");
    };
}

fn match_on_lookup(items: &[u32], text: &str) -> u32 {
    match text.get(..2) {
        Some("on") => {}
        Some("no") => return 0,
        _ => unreachable!("only these two"),
    }
    match (items.first(), items.get(1)) {
        (Some(first), Some(second)) => first + second,
        (None, _) => 0,
        (_, None) => panic!("only one item"),
    };
    match items.get(0) {
        Some(item) => *item,
        None => panic!("empty"),
    }
}

fn if_let(items: &[u32], strict: bool) {
    let first = if let Some(first) = items.first() {
        *first
    } else {
        panic!("empty")
    };
    let second = if let Some(second) = items.get(1) {
        *second
    } else {
        None.expect("only one item")
    };
    if items.get(2).is_none() {
        panic!("only two items");
    }
    if items.get(3).is_some() && strict {
        println!("four items");
    } else if strict {
        panic!("only three items");
    } else {
        unreachable!();
    }
}

// ---------- Something between the lookup and the panic ----------

fn adapters(items: &mut [String], numbers: &[Option<u32>], maps: &[HashMap<u32, u32>]) {
    numbers.first().copied().expect("not empty");
    items.first().cloned().expect("not empty");
    items.first().as_ref().expect("not empty");
    items.first().map(String::as_str).expect("not empty");
    items
        .first()
        .map(|item| item.len())
        .filter(|length| *length > 0)
        .expect("not empty");
    items
        .first()
        .and_then(|item| item.parse::<u32>().ok())
        .expect("a number");
    items.first().ok_or("empty").expect("not empty");
    items
        .first()
        .ok_or_else(|| "empty".to_string())
        .map_err(|error| error.len())
        .expect("not empty");
    items.first_mut().as_mut().expect("not empty").clear();
    items.first_mut().as_deref_mut().expect("not empty");
    items
        .first()
        .map(|item| item)
        .as_deref()
        .expect("not empty");
    numbers.first().copied().flatten().expect("a number");
    maps.iter()
        .next()
        .and_then(|map| map.get(&1))
        .expect("inserted before");
    items.get(0).zip(items.get(1)).expect("two items");
    items
        .iter()
        .find(|item| item.is_empty())
        .or_else(|| items.first())
        .expect("not empty");
    { items.first() }.expect("not empty");
}

fn bindings(items: &[u32], text: &str, from_end: bool) {
    let first = items.first();
    first.expect("not empty");

    let second = items.get(1);
    let copied = second.copied();
    match copied {
        Some(item) => println!("{item}"),
        None => panic!("only one item"),
    }

    let start = text.get(..3);
    let Some(start) = start else {
        panic!("too short");
    };

    let edge = if from_end {
        items.last()
    } else {
        items.first()
    };
    edge.expect("not empty");
}

// ---------- Indexing that Clippy doesn't see ----------

fn index_operator(
    hash_map: &mut HashMap<String, u32>,
    btree_map: BTreeMap<u32, u32>,
    mut queue: VecDeque<u32>,
    mut table: Table,
    value: &mut Value,
    key: &str,
) {
    let _ = hash_map[key];
    let _ = btree_map[&1];
    let _ = &queue[0];
    queue[0] = 1;
    let _ = table[0];
    table[0] += 1;
    value["key"] = Value::Null;
}

fn index_as_function(items: &mut Vec<u32>, text: &str) {
    items.index(0);
    *items.index_mut(0) = 1;
    Index::index(items, 1..2);
    <str as Index<Range<usize>>>::index(text, 1..2);
}

fn split_at(text: &mut str, items: &mut [u32], shared: SharedText) {
    text.split_at(1);
    text.split_at_mut(1);
    shared.split_at(1);
    items.split_at(1);
    items.split_at_mut(1);
    str::split_at(text, 1);
}

fn unchecked(text: &str, items: &mut [u32]) {
    unsafe {
        text.get_unchecked(1..2);
        items.get_unchecked(1);
        items.get_unchecked_mut(1);
        items.split_at_unchecked(1);
        items.split_at_mut_unchecked(1);
        items.get(1).unwrap_unchecked();
        match items.get(2) {
            Some(item) => *item,
            None => std::hint::unreachable_unchecked(),
        };
    }
}

// ---------- Attempts to get around the lint ----------

fn position_of_an_iterator(items: &[u32], text: &str) {
    items.iter().nth(2).expect("three items");
    text.chars().nth(2).expect("three letters");
    text.chars().rev().nth_back(2).expect("three letters");
    items.iter().skip(2).next().expect("three items");
}

fn slice_patterns(items: &[u32], words: Vec<&str>) {
    let [first, ..] = items else {
        unreachable!("not empty");
    };
    let [_, second] = words.as_slice() else {
        panic!("two words");
    };
    let last = if let [.., last] = items {
        last
    } else {
        panic!("empty")
    };
    let &[third, fourth] = items else {
        panic!("two items");
    };
    match items {
        [only] => {}
        [_, _, ..] => {}
        [] => unreachable!("not empty"),
    }
    match words.as_slice() {
        [name, value] => {}
        _ => panic!("two words"),
    }
}

fn missing(what: &str) -> ! {
    eprintln!("{what}");
    panic!("missing")
}

fn helper_that_panics(items: &[u32]) {
    items.get(1).unwrap_or_else(|| missing("two items"));
    let Some(third) = items.get(2) else {
        missing("three items");
    };
}

fn context_of_anyhow(items: &[u32]) {
    items.get(1).context("two items").expect("two items");
    items
        .get(2)
        .with_context(|| "three items")
        .expect("three items");
}

fn called_as_functions(items: &[u32], map: &HashMap<u32, u32>) {
    Option::expect(items.get(0), "not empty");
    <[u32]>::first(items).expect("not empty");
    HashMap::get(map, &1).expect("inserted before");
}

macro_rules! item_at {
    ($items:expr, $index:expr) => {
        $items.get($index).expect("in bounds")
    };
}

fn own_macro(items: &[u32]) {
    item_at!(items, 3);
}

const fn const_function(items: &[u32]) -> &u32 {
    items.first().expect("not empty")
}

static LENGTHS: LazyLock<u32> = LazyLock::new(|| {
    let lengths = [1, 2, 3];
    *lengths.get(lengths.len() / 2).expect("three items")
});

// ================== SHOULD NOT FIRE ==================

fn handled(items: &[u32], text: &str, map: &HashMap<String, u32>) -> Option<u32> {
    let first = items.first()?;
    let second = items.get(1).copied().unwrap_or_default();
    let third = items.get(2).unwrap_or(&3);
    let fourth = items.get(3).unwrap_or_else(|| first);
    let Some(start) = text.get(..3) else {
        return None;
    };
    let last = match items.last() {
        Some(last) => last,
        None => return None,
    };
    for (key, value) in map {
        let Some(item) = items.get(*value as usize) else {
            continue;
        };
        let Some(other) = map.get(key.trim()) else {
            println!("no such key");
            break;
        };
    }
    if items.get(4).is_none() {
        return None;
    }
    items.iter().nth(5).copied()
}

fn quit(message: &str) -> ! {
    eprintln!("{message}");
    std::process::exit(1)
}

fn leaves_the_program(items: &[u32]) -> u32 {
    let Some(first) = items.first() else {
        std::process::exit(1);
    };
    items.get(1).unwrap_or_else(|| std::process::abort());
    items.get(2).unwrap_or_else(|| quit("only two items"));
    match items.get(2) {
        Some(item) => *item,
        None => {
            eprintln!("only two items");
            std::process::exit(1)
        }
    }
}

// The panic isn't there because the element is missing.
fn panics_for_another_reason(items: &[u32], strict: bool) -> u32 {
    match items.get(0) {
        Some(0) => panic!("zero"),
        Some(item) => *item,
        None => 0,
    };
    match items.get(0) {
        None => 0,
        Some(1) => 1,
        _ => panic!("neither missing nor one"),
    };
    match (items.first(), strict) {
        (Some(first), true) => *first,
        (None, _) => 0,
        (Some(_), false) => unreachable!("always strict"),
    };
    let [] = items else {
        panic!("too many");
    };
    match items {
        [] => {}
        [0, ..] => panic!("zero"),
        _ => {}
    }
    match [strict, strict] {
        [true, _] => {}
        _ => unreachable!("always strict"),
    }
    if let Some(first) = items.first() {
        panic!("not empty");
    }
    match items.first() {
        Some(first) => *first,
        None if strict => return 0,
        None => {
            if strict {
                panic!("empty");
            }
            1
        }
    }
}

struct Window {
    title: OnceCell<String>,
    entities: Entities,
}

/// Has a `get`, but nothing in it has a position or a key that `[]` takes.
struct Entities;

impl Entities {
    fn get(&self, id: u32) -> Option<&u32> {
        None
    }

    fn first(&self) -> Option<&u32> {
        None
    }
}

fn unrelated_methods(window: &Window, name: &OnceLock<String>, cell: &Cell<Option<u32>>) {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    window.title.get().expect("set at the start");
    name.get().expect("set at the start");
    cell.get().expect("set at the start");
    window.entities.get(1).expect("still open");
    window.entities.first().expect("still open");
    COUNT
        .load(Ordering::Relaxed)
        .checked_add(1)
        .expect("no overflow");
}

fn not_a_lookup(text: &str, items: &mut Vec<u32>, mutex: &Mutex<u32>) {
    "12".parse::<u32>().expect("a number");
    text.find('a').expect("contains an a");
    text.chars().next().expect("not empty");
    text.strip_prefix("a").expect("starts with an a");
    text.lines().last().expect("not empty");
    items.iter().max().expect("not empty");
    items.pop().expect("not empty");
    mutex.lock().expect("not poisoned");
    mutex.lock().unwrap_or_else(|error| panic!("{error}"));
    let Some(position) = text.find('b') else {
        panic!("contains a b");
    };
    items.first().or(Some(&1)).expect("has a default");
}

// `Value` answers with `Null` when the key is missing.
fn json(value: &Value) {
    let _ = &value["params"]["name"];
}

// Clippy reports the first four, and a full range never panics.
fn clippy_sees_these(items: &mut Vec<u32>, array: [u32; 4], text: &str, shared: SharedText) {
    let _ = items[0];
    let _ = &array[1..];
    let _ = &text[1..2];
    let _ = &shared[1..2];
    let _ = std::ffi::OsString::new()[..].len();
    items.index(..);
}

const FIRST: &u32 = [1, 2, 3].first().expect("three items");
static HALVES: (&str, &str) = "ab".split_at(1);

fn other_crate(items: &[u32]) {
    gpui::first_or_panic!(items);
}
