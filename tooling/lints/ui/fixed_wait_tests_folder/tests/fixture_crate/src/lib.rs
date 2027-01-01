// compile-flags: --test --force-warn fixed_wait_in_test
#![allow(unused)]
fn prod_sleep() { std::thread::sleep(std::time::Duration::from_millis(10)); }
fn main() {}
