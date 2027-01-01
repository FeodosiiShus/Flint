// compile-flags: --force-warn too_many_parameters
// Tests for the `too_many_parameters` lint.

#![allow(unused)]

extern crate gpui;

use gpui::{
    App, AppContext, AsyncApp, AsyncWindowContext, BenchAppContext, BenchWindowContext, Context,
    HeadlessAppContext, TestApp, TestAppContext, VisualTestAppContext, VisualTestContext, Window,
};

fn main() {}

// ==================== SHOULD FIRE ====================

// One above the limit: 4 parameters.
fn four_parameters(a: u8, b: u8, c: u8, d: u8) {}

struct Many {
    a: u8,
    b: u8,
    c: u8,
    d: u8,
}

impl Many {
    fn four_method_parameters(&self, a: u8, b: u8, c: u8, d: u8) {}
    fn four_associated_parameters(a: u8, b: u8, c: u8, d: u8) {}
}

trait ManyTrait {
    fn many_trait_parameters(&self, a: u8, b: u8, c: u8, d: u8);
}

// A tuple counts as many times as it has elements.
fn tuple_parameter((a, b, c, d): (u8, u8, u8, u8)) {}

fn tuple_plus_one((a, b): (u8, u8), c: u8, d: u8) {}

// Values that would be parameters if they were not GPUI contexts still
// count after the contexts are left out.
fn contexts_plus_four(a: u8, b: u8, c: u8, d: u8, _cx: &mut Context<()>) {}

// A closure bound to a name.
fn closure_bound() {
    let _f = |a: u8, b: u8, c: u8, d: u8| {};
}

// An `unsafe` closure bound to a name is counted like any other closure.
fn unsafe_closure_bound() {
    let _f: unsafe fn(u8, u8, u8, u8) = |a: u8, b: u8, c: u8, d: u8| {};
}

// A local type that shares a name with a GPUI context counts too.
fn fake_contexts_too(a: u8, b: u8, c: u8, _w: &fake::Window, _x: &fake::Context<()>) {}

// A nested tuple counts its elements too.
fn nested_tuple(((a, b), c, d): ((u8, u8), u8, u8)) {}

// A closure assigned to a field or a variable is bound to a name.
struct Holder {
    f: fn(u8, u8, u8, u8),
}

fn closure_assigned(mut holder: Holder, mut f: fn(u8, u8, u8, u8)) {
    holder.f = |a: u8, b: u8, c: u8, d: u8| {};
    f = |a: u8, b: u8, c: u8, d: u8| {};
}

// ================== SHOULD NOT FIRE ==================

// At the limit: 3 parameters are fine, free, method, trait method,
// associated function and closure bound to a name alike.
fn three_parameters(a: u8, b: u8, c: u8) {}

struct AtLimit;

impl AtLimit {
    fn three_method_parameters(&self, a: u8, b: u8, c: u8) {}
    fn three_associated_parameters(a: u8, b: u8, c: u8) {}
    fn only_self(&self) {}
}

trait AtLimitTrait {
    fn three_trait_parameters(&self, a: u8, b: u8, c: u8);
    fn no_parameters(&self);
}

fn tuple_at_limit((a, b, c): (u8, u8, u8)) {}

fn closure_bound_at_limit() {
    let _f = |a: u8, b: u8, c: u8| {};
}

// A closure that is not bound to a name is not a function anyone calls by
// its parameters, so it is not reported.
fn closure_not_bound() {
    (|a: u8, b: u8, c: u8, d: u8| {})(1, 2, 3, 4);
}

// GPUI contexts do not count, recognized by type.
fn with_window(a: u8, b: u8, c: u8, _window: &mut Window) {}

fn with_app(a: u8, b: u8, c: u8, _app: &mut App) {}

fn with_context(a: u8, b: u8, c: u8, _cx: &mut Context<()>) {}

fn with_async_app(a: u8, b: u8, c: u8, _cx: &mut AsyncApp) {}

fn with_async_window_context(a: u8, b: u8, c: u8, _cx: &mut AsyncWindowContext) {}

struct WithContexts;

impl WithContexts {
    fn method_with_contexts(
        &self,
        a: u8,
        b: u8,
        c: u8,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
    }
}

// The test forms of the contexts do not count either.
fn with_test_contexts(
    a: u8,
    b: u8,
    c: u8,
    _cx: &mut TestAppContext,
    _window: &mut VisualTestContext,
) {
}

fn with_test_app(a: u8, b: u8, c: u8, _app: &mut TestApp) {}

fn with_visual_test_app_context(a: u8, b: u8, c: u8, _cx: &mut VisualTestAppContext) {}

fn with_bench_app_context(a: u8, b: u8, c: u8, _cx: &mut BenchAppContext<'_, '_>) {}

fn with_bench_window_context(a: u8, b: u8, c: u8, _cx: &mut BenchWindowContext<'_, '_>) {}

fn with_headless_app_context(a: u8, b: u8, c: u8, _cx: &mut HeadlessAppContext) {}

// A generic context does not count either, in every written form.
fn with_impl_app_context(a: u8, b: u8, c: u8, _cx: impl AppContext) {}

fn with_ref_impl_app_context(a: u8, b: u8, c: u8, _cx: &mut impl AppContext) {}

fn with_ref_impl_clone_app_context(a: u8, b: u8, c: u8, _cx: &mut (impl AppContext + Clone)) {}

fn with_generic_app_context<C: AppContext>(a: u8, b: u8, c: u8, _cx: &mut C) {}

// A type that merely shares a name is not the GPUI type, so it counts.
mod fake {
    pub struct Window;
    pub struct Context<T>(pub std::marker::PhantomData<T>);
}

fn fake_contexts(a: u8, b: u8, _w: & fake::Window, _x: &fake::Context<()>) {}

// An implementation of a trait method has the trait's signature: the trait
// method is reported, not every implementation.
struct ImplsManyTrait;

impl ManyTrait for ImplsManyTrait {
    fn many_trait_parameters(&self, _a: u8, _b: u8, _c: u8, _d: u8) {}
}

// An `extern` function is an ABI, not written here.
extern "C" {
    fn from_extern(a: u8, b: u8, c: u8, d: u8);
}

// An item from a macro is not reported: its parameters are not written here.
macro_rules! many_parameters {
    () => {
        fn from_macro(a: u8, b: u8, c: u8, d: u8) {}
    };
}

many_parameters!();

// A closure from a macro is not reported either.
macro_rules! many_closure {
    () => {
        |a: u8, b: u8, c: u8, d: u8| {}
    };
}

fn closure_from_macro() {
    let _f = many_closure!();
}
