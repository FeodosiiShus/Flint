// compile-flags: --cfg feature="test-support" --cfg feature="bench-support"

// The `disguised_indexing` lint leaves code alone that no build of the app contains. CI compiles
// the crates with the features for tests, so this code is there without `--test`.

#![allow(unused, unexpected_cfgs, clippy::all)]

fn main() {}

// ==================== SHOULD FIRE ====================

#[cfg(not(test))]
fn not_in_tests(items: &[u32]) {
    items.first().expect("not empty");
}

#[cfg(not(feature = "other"))]
fn without_a_feature(items: &[u32]) {
    items.first().expect("not empty");
}

#[cfg(any(debug_assertions, feature = "test-support"))]
fn in_debug_builds_too(items: &[u32]) {
    items.first().expect("not empty");
}

#[cfg(all(debug_assertions, not(feature = "other")))]
fn in_debug_builds(items: &[u32]) {
    items.first().expect("not empty");
}

fn after_a_statement_for_tests(items: &[u32]) {
    #[cfg(feature = "test-support")]
    println!("in a test");
    items.first().expect("not empty");
}

// ================== SHOULD NOT FIRE ==================

#[cfg(feature = "test-support")]
fn with_the_feature_for_tests(items: &[u32]) {
    items.first().expect("not empty");
}

#[cfg(feature = "bench-support")]
fn with_the_feature_for_benches(items: &[u32]) {
    items.first().expect("not empty");
}

#[cfg(any(test, feature = "test-support"))]
mod fakes {
    struct FakeServer(Vec<u32>);

    impl FakeServer {
        fn first(&self) -> u32 {
            let Some(first) = self.0.first() else {
                panic!("not empty");
            };
            *first
        }
    }

    mod nested {
        fn halves(items: &[u32]) -> (&[u32], &[u32]) {
            items.split_at(1)
        }
    }
}

#[cfg(all(debug_assertions, any(test, feature = "test-support")))]
fn in_debug_builds_of_tests(items: &[u32]) {
    items.first().expect("not empty");
}

#[cfg(any(
    all(test, unix),
    all(feature = "bench-support", not(feature = "other"))
))]
fn in_nested_conditions(items: &[u32]) {
    items.first().expect("not empty");
}

#[cfg(debug_assertions)]
#[cfg(feature = "test-support")]
fn with_two_attributes(items: &[u32]) {
    items.first().expect("not empty");
}

fn parts_of_a_function(items: &[u32], strict: bool) {
    #[cfg(feature = "test-support")]
    let first = items.first().expect("not empty");
    #[cfg(feature = "test-support")]
    let Some(second) = items.get(1) else {
        panic!("two items");
    };
    #[cfg(any(test, feature = "test-support"))]
    {
        items.get(2).expect("three items");
    }
    match strict {
        #[cfg(feature = "test-support")]
        true => {
            items.get(3).expect("four items");
        }
        _ => {}
    }
}
