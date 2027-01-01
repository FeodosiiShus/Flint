// compile-flags: --force-warn string_error
// Tests for the `string_error` lint.

#![allow(unused)]
#![feature(associated_type_defaults)]

fn main() {}

// ==================== SHOULD FIRE ====================

fn by_string() -> Result<u8, String> { todo!() }

fn by_str<'a>() -> Result<u8, &'a str> { todo!() }

fn by_static_str() -> Result<u8, &'static str> { todo!() }

fn by_std_path() -> std::result::Result<u8, String> { todo!() }

fn qualified() -> Result<u8, std::string::String> { todo!() }

fn ret_ref_outer() -> (u8, Result<u8, String>) { todo!() }

type AliasString = Result<u8, String>;
type AliasStr = Result<u8, &'static str>;
type NestedAlias = Option<Result<u8, String>>;

struct S;

impl S {
    fn method_string(&self) -> Result<u8, String> { todo!() }
    fn associated_str() -> Result<u8, &'static str> { todo!() }
    fn method_param(&self, r: Result<u8, String>) -> u8 { 0 }
}

trait WithBadSignature {
    fn trait_string(&self) -> Result<u8, String>;
    fn trait_str(&self) -> Result<u8, &'static str>;
    fn trait_param(&self, r: Result<u8, String>) -> u8;
}

type FnPtrAlias = fn() -> Result<u8, String>;

type ErrStr<'a> = &'a str;
type ErrStaticStr = &'static str;

fn by_alias_str() -> Result<u8, ErrStr<'static>> { todo!() }
fn by_alias_static_str() -> Result<u8, ErrStaticStr> { todo!() }

type ResultViaAliasStr = Result<u8, ErrStaticStr>;
type ResultViaAliasRef = Result<u8, ErrStr<'static>>;

fn param_position(r: Result<u8, String>) -> u8 { 0 }
fn param_position_str(r: Result<u8, &'static str>) -> u8 { 0 }

struct Impls2;

trait WithOut2 {
    type Out;
}

impl WithOut2 for Impls2 {
    type Out = Result<u8, String>;
}

trait WithBadOutDefault {
    type Out = Result<u8, String>;
}

// ================== SHOULD NOT FIRE ====================

fn ok_anyhow_like() -> std::result::Result<u8, std::io::Error> { todo!() }
fn ok_other_error() -> Result<u8, u8> { todo!() }
fn ok_boxed() -> Result<u8, Box<dyn std::error::Error>> { todo!() }
fn ok_string_in_ok() -> Result<String, u8> { todo!() }
fn ok_param_result(r: Result<u8, u8>) -> u8 { 0 }
fn string_param(x: String) -> u8 { 0 }
fn option_string() -> Option<String> { todo!() }
fn other_result() -> std::collections::HashMap<String, String> { todo!() }
struct NotResult<T, E>(T, E);
fn not_result() -> NotResult<u8, String> { todo!() }

type OkAlias = std::result::Result<u8, std::io::Error>;
type OkOther = Result<u8, u8>;

struct Impls;

trait WithOut {
    type Out;
}

impl WithOut for Impls {
    type Out = u8;
}

// The trait method itself is the one place that is reported; its
// implementations are not.
trait ForeignLike {
    fn dictated_ok(&self) -> Result<u8, u8>;
}

trait Dictating {
    fn dictated(&self) -> Result<u8, String>;
}

impl ForeignLike for Impls {
    fn dictated_ok(&self) -> Result<u8, u8> { todo!() }
}

impl Dictating for Impls {
    fn dictated(&self) -> Result<u8, String> { todo!() }
}

// An item from a macro is not reported: its signature is not written here.
macro_rules! bad_fn {
    () => {
        fn from_macro() -> Result<u8, String> { todo!() }
    };
}

bad_fn!();
