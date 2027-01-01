// compile-flags: --force-warn too_many_methods
// Tests for the `too_many_methods` lint.

#![allow(unused)]

fn main() {}

// ==================== SHOULD FIRE ====================

// One above the limit for a type: 21 methods in one impl block.
struct TwentyOneMethods;

impl TwentyOneMethods {
    fn m01(&self) {}
    fn m02(&self) {}
    fn m03(&self) {}
    fn m04(&self) {}
    fn m05(&self) {}
    fn m06(&self) {}
    fn m07(&self) {}
    fn m08(&self) {}
    fn m09(&self) {}
    fn m10(&self) {}
    fn m11(&self) {}
    fn m12(&self) {}
    fn m13(&self) {}
    fn m14(&self) {}
    fn m15(&self) {}
    fn m16(&self) {}
    fn m17(&self) {}
    fn m18(&self) {}
    fn m19(&self) {}
    fn m20(&self) {}
    fn m21(&self) {}
}

// Methods of all inherent impl blocks of a type in the crate are counted
// together: 11 here and 10 there is 21.
struct SplitMethods;

impl SplitMethods {
    fn s01(&self) {}
    fn s02(&self) {}
    fn s03(&self) {}
    fn s04(&self) {}
    fn s05(&self) {}
    fn s06(&self) {}
    fn s07(&self) {}
    fn s08(&self) {}
    fn s09(&self) {}
    fn s10(&self) {}
    fn s11(&self) {}
}

impl SplitMethods {
    fn t01(&self) {}
    fn t02(&self) {}
    fn t03(&self) {}
    fn t04(&self) {}
    fn t05(&self) {}
    fn t06(&self) {}
    fn t07(&self) {}
    fn t08(&self) {}
    fn t09(&self) {}
    fn t10(&self) {}
}

// An enum is a type too.
enum ManyEnumMethods {
    A,
}

impl ManyEnumMethods {
    fn e01(&self) {}
    fn e02(&self) {}
    fn e03(&self) {}
    fn e04(&self) {}
    fn e05(&self) {}
    fn e06(&self) {}
    fn e07(&self) {}
    fn e08(&self) {}
    fn e09(&self) {}
    fn e10(&self) {}
    fn e11(&self) {}
    fn e12(&self) {}
    fn e13(&self) {}
    fn e14(&self) {}
    fn e15(&self) {}
    fn e16(&self) {}
    fn e17(&self) {}
    fn e18(&self) {}
    fn e19(&self) {}
    fn e20(&self) {}
    fn e21(&self) {}
}

// One above the limit for a trait: 11 methods, with and without a body.
trait ManyTraitMethods {
    fn a01(&self);
    fn a02(&self) {}
    fn a03(&self) {}
    fn a04(&self) {}
    fn a05(&self) {}
    fn a06(&self) {}
    fn a07(&self) {}
    fn a08(&self) {}
    fn a09(&self) {}
    fn a10(&self) {}
    fn a11(&self) {}
}

// ================== SHOULD NOT FIRE ==================

// At the limit: 20 methods for a type, 10 for a trait.
struct TwentyMethods;

impl TwentyMethods {
    fn n01(&self) {}
    fn n02(&self) {}
    fn n03(&self) {}
    fn n04(&self) {}
    fn n05(&self) {}
    fn n06(&self) {}
    fn n07(&self) {}
    fn n08(&self) {}
    fn n09(&self) {}
    fn n10(&self) {}
    fn n11(&self) {}
    fn n12(&self) {}
    fn n13(&self) {}
    fn n14(&self) {}
    fn n15(&self) {}
    fn n16(&self) {}
    fn n17(&self) {}
    fn n18(&self) {}
    fn n19(&self) {}
    fn n20(&self) {}
}

trait TenTraitMethods {
    fn b01(&self);
    fn b02(&self) {}
    fn b03(&self) {}
    fn b04(&self) {}
    fn b05(&self) {}
    fn b06(&self) {}
    fn b07(&self) {}
    fn b08(&self) {}
    fn b09(&self) {}
    fn b10(&self) {}
}

// Associated constants and types are not methods.
struct WithAssociatedItems;

impl WithAssociatedItems {
    const LIMIT: u8 = 0;
}

trait Helper {
    const NAME: &'static str;
    type Output;
    fn help(&self) -> Self::Output;
}

impl Helper for WithAssociatedItems {
    const NAME: &'static str = "x";
    type Output = u8;
    fn help(&self) -> u8 {
        0
    }
}

// Trait implementations do not count towards a type's methods: the trait
// over the limit is reported at the trait, not at every type that
// implements it.
trait Extra {
    fn extra01(&self) {}
    fn extra02(&self) {}
    fn extra03(&self) {}
    fn extra04(&self) {}
    fn extra05(&self) {}
    fn extra06(&self) {}
    fn extra07(&self) {}
    fn extra08(&self) {}
    fn extra09(&self) {}
    fn extra10(&self) {}
}

impl Extra for WithAssociatedItems {}

// An item from a macro is not reported: its methods are not written here.
macro_rules! many_methods {
    () => {
        struct FromMacro;
        impl FromMacro {
            fn x01(&self) {}
            fn x02(&self) {}
            fn x03(&self) {}
            fn x04(&self) {}
            fn x05(&self) {}
            fn x06(&self) {}
            fn x07(&self) {}
            fn x08(&self) {}
            fn x09(&self) {}
            fn x10(&self) {}
            fn x11(&self) {}
            fn x12(&self) {}
            fn x13(&self) {}
            fn x14(&self) {}
            fn x15(&self) {}
            fn x16(&self) {}
            fn x17(&self) {}
            fn x18(&self) {}
            fn x19(&self) {}
            fn x20(&self) {}
            fn x21(&self) {}
        }
    };
}

many_methods!();
