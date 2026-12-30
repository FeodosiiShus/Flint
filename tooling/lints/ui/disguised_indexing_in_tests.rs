// compile-flags: --test

// The `disguised_indexing` lint leaves tests alone.

#![allow(unused)]

fn helper(items: &[u32]) -> &u32 {
    items.first().expect("not empty")
}

#[test]
fn first() {
    let items = std::collections::VecDeque::from([1, 2]);
    assert_eq!(items[0], *items.front().expect("two items"));
}

#[cfg(test)]
mod tests {
    fn helper(items: &[u32]) -> (&[u32], &[u32]) {
        items.split_at(1)
    }
}
