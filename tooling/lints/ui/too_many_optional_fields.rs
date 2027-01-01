// compile-flags: --force-warn too_many_optional_fields
// Tests for the `too_many_optional_fields` lint.

#![allow(unused)]

fn main() {}

type Maybe<T> = Option<T>;
type AlsoMaybe<T> = Maybe<T>;

// ==================== SHOULD FIRE ====================

struct FourOptional {
    a: Option<u8>,
    b: Option<u8>,
    c: Option<u8>,
    d: Option<u8>,
}

// An alias of `Option` counts, also through a second alias.
struct FourOptionalAlias {
    a: Maybe<u8>,
    b: AlsoMaybe<u8>,
    c: Option<u8>,
    d: Maybe<u8>,
}

struct FourOptionalTuple(Option<u8>, Maybe<u8>, Option<u8>, AlsoMaybe<u8>);

enum ManyOptionalVariants {
    StructVariant {
        a: Option<u8>,
        b: Maybe<u8>,
        c: Option<u8>,
        d: Option<u8>,
    },
    TupleVariant(Option<u8>, Option<u8>, Maybe<u8>, Option<u8>),
    UnitVariant,
}

struct GenericOptional<T> {
    a: Option<T>,
    b: Option<T>,
    c: Option<T>,
    d: Option<T>,
}

struct SixOptional {
    a: Option<u8>,
    b: Maybe<u8>,
    c: Option<u8>,
    d: AlsoMaybe<u8>,
    e: Option<u8>,
    f: Option<u8>,
}

// ================== SHOULD NOT FIRE ==================

// At the limit: 3 optional fields are fine, however many other fields
// the struct has.
struct ThreeOptional {
    a: Option<u8>,
    b: Maybe<u8>,
    c: Option<u8>,
    d: u8,
    e: u8,
    f: u8,
    g: u8,
    h: u8,
    i: u8,
    j: u8,
}

struct ThreeOptionalTuple(Option<u8>, Option<u8>, Maybe<u8>, u8);

enum AtLimitVariants {
    StructVariant {
        a: Option<u8>,
        b: Option<u8>,
        c: Maybe<u8>,
        d: u8,
    },
    TupleVariant(Option<u8>, Maybe<u8>, Option<u8>),
    UnitVariant,
}

struct NoOptional {
    a: u8,
    b: u8,
    c: u8,
    d: u8,
}

// `Option` inside another type is not an optional field.
struct NestedOptional {
    a: Vec<Option<u8>>,
    b: Option<Vec<Option<u8>>>,
    c: Vec<Option<u8>>,
    d: Vec<Option<u8>>,
}

// A local type that merely shares the name `Option` is not `core`'s
// `Option`, so these fields are not optional.
mod fake_option {
    #[allow(dead_code)]
    pub enum Option<T> {
        Some(T),
        None,
    }

    pub struct NotOptional {
        pub a: Option<u8>,
        pub b: Option<u8>,
        pub c: Option<u8>,
        pub d: Option<u8>,
    }
}

// An item from a macro is not reported: its fields are not written here.
macro_rules! many_optional {
    () => {
        struct FromMacro {
            a: Option<u8>,
            b: Option<u8>,
            c: Option<u8>,
            d: Option<u8>,
        }
    };
}

many_optional!();
