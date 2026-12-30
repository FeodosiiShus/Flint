// The `disguised_indexing` lint leaves examples and benches alone, which cargo finds in the folders
// `examples` and `benches`.

#![allow(unused)]

fn main() {
    let items = [1, 2, 3];
    items.get(items.len() / 2).expect("three items");
}
