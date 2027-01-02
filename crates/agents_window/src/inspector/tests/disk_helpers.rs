//! Test helpers calling the disk sync operations of an inspector.

use super::super::*;

pub(super) fn sync_disk_watch(inspector: &mut Inspector, cx: &mut Context<Inspector>) {
    let (disk_sync, _disk_refresh, mut parts) = disk_parts!(inspector);
    disk_sync.sync_disk_watch(&mut parts, cx);
}

pub(super) fn read_file_again(
    inspector: &mut Inspector,
    path: &Path,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    let (disk_sync, _disk_refresh, mut parts) = disk_parts!(inspector);
    disk_sync.read_file_again(&mut parts, path, window, cx);
}

pub(super) fn start_load(
    inspector: &mut Inspector,
    path: &Path,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    let (disk_sync, _disk_refresh, mut parts) = disk_parts!(inspector);
    disk_sync.start_load(&mut parts, path, window, cx);
}

pub(super) fn read_disk_again(
    inspector: &mut Inspector,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    let (disk_sync, disk_refresh, mut parts) = disk_parts!(inspector);
    disk_sync.read_disk(&mut parts, disk_refresh, window, cx);
}

pub(super) fn set_on_screen(
    inspector: &mut Inspector,
    on_screen: bool,
    cx: &mut Context<Inspector>,
) {
    let (disk_sync, _disk_refresh, mut parts) = disk_parts!(inspector);
    disk_sync.apply_on_screen(&mut parts, on_screen, cx);
}
