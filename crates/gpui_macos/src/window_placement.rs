use cocoa::{
    appkit::{NSWindowCollectionBehavior, NSWindowStyleMask},
    foundation::NSRect,
};
use gpui::{AnyWindowHandle, Bounds, Pixels};
use objc::{runtime::Sel, sel, sel_impl};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FullscreenTransition {
    WillEnter,
    DidEnter,
    DidFailToEnter,
    WillExit,
    DidExit,
    DidFailToExit,
}

impl FullscreenTransition {
    pub(crate) const ALL: [Self; 6] = [
        Self::WillEnter,
        Self::DidEnter,
        Self::DidFailToEnter,
        Self::WillExit,
        Self::DidExit,
        Self::DidFailToExit,
    ];

    pub(crate) fn selector(self) -> Sel {
        match self {
            Self::WillEnter => sel!(windowWillEnterFullScreen:),
            Self::DidEnter => sel!(windowDidEnterFullScreen:),
            Self::DidFailToEnter => sel!(windowDidFailToEnterFullScreen:),
            Self::WillExit => sel!(windowWillExitFullScreen:),
            Self::DidExit => sel!(windowDidExitFullScreen:),
            Self::DidFailToExit => sel!(windowDidFailToExitFullScreen:),
        }
    }

    pub(crate) fn from_selector(selector: Sel) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|transition| transition.selector() == selector)
    }

    pub(crate) fn leaves_window_fullscreen(self) -> bool {
        matches!(self, Self::WillEnter | Self::DidEnter | Self::DidFailToExit)
    }

    pub(crate) fn titlebar_appears_transparent(
        self,
        transparent_titlebar: bool,
        opaque_fullscreen_titlebar: bool,
    ) -> bool {
        transparent_titlebar && !(self.leaves_window_fullscreen() && opaque_fullscreen_titlebar)
    }
}

pub(crate) struct SimpleFullscreenState {
    pub(crate) frame: NSRect,
    pub(crate) bounds: Bounds<Pixels>,
    pub(crate) style_mask: NSWindowStyleMask,
    pub(crate) cover: Option<FullscreenCover>,
}

pub(crate) struct FullscreenCover {
    pub(crate) host: AnyWindowHandle,
    pub(crate) collection_behavior: NSWindowCollectionBehavior,
}

/// Where a window is on screen, for another one to take its place.
#[derive(Clone, Copy)]
pub(crate) struct WindowPlacement {
    /// The frame outside of full screen.
    pub(crate) frame: NSRect,
    pub(crate) bounds: Bounds<Pixels>,
    pub(crate) mode: PlacementMode,
}

#[derive(Clone, Copy)]
pub(crate) enum PlacementMode {
    Windowed,
    Fullscreen {
        host: AnyWindowHandle,
        screen_frame: NSRect,
    },
    SimpleFullscreen {
        screen_frame: NSRect,
    },
}

pub(crate) enum SimpleFullscreenPlan {
    Enter { screen_frame: NSRect },
    Exit(SimpleFullscreenState),
}
