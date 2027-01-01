// compile-flags: --test --force-warn fixed_wait_in_test
#![allow(unused)]
#[test]
fn fire_sleep_in_own_tests_folder() { std::thread::sleep(std::time::Duration::from_millis(10)); }
