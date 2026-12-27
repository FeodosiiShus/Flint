//! Where a link goes that the view showing it has no handler of its own for, such as one in a
//! commit message or a diagnostic. This crate is below the one that knows how to follow a link,
//! which tells it here.

use gpui::{App, Global, Window};

pub struct LinkOpener(pub fn(&str, &mut Window, &mut App));

impl Global for LinkOpener {}

pub(crate) fn follow(url: &str, window: &mut Window, cx: &mut App) {
    match cx.try_global::<LinkOpener>() {
        Some(&LinkOpener(open)) => open(url, window, cx),
        None => cx.open_url(url),
    }
}
