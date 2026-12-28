use std::{path::Path, time::Duration};

use gpui::TestAppContext;
use util::paths::home_dir;

use super::folder_place;
use crate::{sidebar::tests::TestWindow, tests::shell::install_every_harness};

#[test]
fn folder_place_is_the_compacted_parent_of_the_folder() {
    let home = home_dir();
    let nested = home.join("work/project");
    assert_eq!(
        folder_place(&nested).as_ref(),
        "~/work",
        "the name stands before its place"
    );
    let direct = home.join("notes");
    assert_eq!(folder_place(&direct).as_ref(), "~");
    assert_eq!(folder_place(Path::new("/code/app")).as_ref(), "/code");
}

#[gpui::test]
async fn a_starting_session_shows_a_turning_ring_with_its_name(cx: &mut TestAppContext) {
    let mut window = TestWindow::new(cx);
    install_every_harness(&mut window);
    window.view.update(&mut window.cx, |this, cx| {
        this.starting = true;
        cx.notify();
    });
    window.draw();
    window.expect_bounds("start-agent-session");
    assert!(
        window.bounds("SPINNER").is_none(),
        "the starting circle uses the turning ring, not a Spinner that redraws the window"
    );
    window.hover("start-agent-session");
    window.cx.executor().advance_clock(Duration::from_secs(1));
    window.draw();
    assert!(
        window.bounds("SURFACE-Tooltip").is_some(),
        "the starting circle says what it is"
    );
}
