// compile-flags: --force-warn too_many_fields
// Tests for the `too_many_fields` lint.

#![allow(unused)]

fn main() {}

// ==================== SHOULD FIRE ====================

struct ElevenFields {
    a: u8,
    b: u8,
    c: u8,
    d: u8,
    e: u8,
    f: u8,
    g: u8,
    h: u8,
    i: u8,
    j: u8,
    k: u8,
}

struct ElevenTuple(u8, u8, u8, u8, u8, u8, u8, u8, u8, u8, u8);

enum ManyFieldVariants {
    StructVariant {
        a: u8,
        b: u8,
        c: u8,
        d: u8,
        e: u8,
        f: u8,
        g: u8,
        h: u8,
        i: u8,
        j: u8,
        k: u8,
    },
    TupleVariant(u8, u8, u8, u8, u8, u8, u8, u8, u8, u8, u8, u8),
    UnitVariant,
}

// A `#[repr(C)]` type that is not in the exception list is still reported:
// its layout is a choice, not a contract, until someone lists it by name.
#[repr(C)]
struct ReprCNotListed {
    a: u8,
    b: u8,
    c: u8,
    d: u8,
    e: u8,
    f: u8,
    g: u8,
    h: u8,
    i: u8,
    j: u8,
    k: u8,
}

// ================== SHOULD NOT FIRE ==================

// At the limit: 10 fields are fine, in every shape.
struct TenFields {
    a: u8,
    b: u8,
    c: u8,
    d: u8,
    e: u8,
    f: u8,
    g: u8,
    h: u8,
    i: u8,
    j: u8,
}

struct TenTuple(u8, u8, u8, u8, u8, u8, u8, u8, u8, u8);

enum AtLimitVariants {
    StructVariant {
        a: u8,
        b: u8,
        c: u8,
        d: u8,
        e: u8,
        f: u8,
        g: u8,
        h: u8,
        i: u8,
        j: u8,
    },
    TupleVariant(u8, u8, u8, u8, u8, u8, u8, u8, u8, u8),
    UnitVariant,
}

struct UnitStruct;

struct EmptyStruct {}

// The one `#[repr(C)]` exception: its layout is the macOS
// `rusage_info_v4` layout, written by the kernel.
#[repr(C)]
struct RusageInfoV4Prefix {
    a: u8,
    b: u8,
    c: u8,
    d: u8,
    e: u8,
    f: u8,
    g: u8,
    h: u8,
    i: u8,
    j: u8,
    k: u8,
}

// An item from a macro is not reported: its fields are not written here.
macro_rules! many_fields {
    () => {
        struct FromMacro {
            a: u8,
            b: u8,
            c: u8,
            d: u8,
            e: u8,
            f: u8,
            g: u8,
            h: u8,
            i: u8,
            j: u8,
            k: u8,
        }
    };
}

many_fields!();
