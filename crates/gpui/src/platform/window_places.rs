use crate::AnyWindowHandle;

/// Keeps track of the windows that are hidden because another window took their place on screen.
///
/// Platforms that implement [`PlatformWindow::take_place_of`](crate::PlatformWindow::take_place_of)
/// share this, so that all of them agree on which window is shown and which ones are hidden.
#[derive(Default)]
pub struct WindowPlaces {
    displaced: Vec<DisplacedWindow>,
    swap_count: usize,
}

struct DisplacedWindow {
    window: AnyWindowHandle,
    /// Always a window that is not displaced itself, so there are no chains to follow.
    replacer: AnyWindowHandle,
    swap: WindowSwapId,
}

/// Identifies one swap, so that hiding a window late does not hide it after a newer swap has
/// brought it back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowSwapId(usize);

/// What has to happen on screen for a window to take the place of another one.
#[derive(Debug, PartialEq, Eq)]
pub struct WindowSwap {
    /// The window to hide once the new one has something to show.
    pub source: AnyWindowHandle,
    /// Whether the window moves to the frame of `source`, or is raised where it already is.
    pub takes_frame: bool,
    /// Windows to show again behind the new one, each with the window whose old frame it gets.
    pub returning: Vec<(AnyWindowHandle, AnyWindowHandle)>,
    /// Passed to [`WindowPlaces::is_displaced_by_swap`] before hiding `source`.
    pub id: WindowSwapId,
}

impl WindowPlaces {
    /// Makes `target` take the place of `source`. With `stays`, a `target` that is on screen
    /// already is only raised. Returns `None` if activating `target` is all there is to do.
    pub fn swap(
        &mut self,
        target: AnyWindowHandle,
        source: AnyWindowHandle,
        stays: bool,
    ) -> Option<WindowSwap> {
        if target == source || self.replacer_of(source).is_some() {
            // The user is not looking at the source, so there is nothing to hide.
            return self.show(target);
        }
        self.forget(target);
        let mut returning = Vec::new();
        for window in self.take_displaced_by(source) {
            returning.push((window, source));
        }
        if !stays {
            for window in self.take_displaced_by(target) {
                returning.push((window, target));
            }
        }
        let id = self.displace(source, target);
        Some(WindowSwap {
            source,
            takes_frame: !stays,
            returning,
            id,
        })
    }

    /// Shows `target` again if it is hidden, in the place of the window that replaced it. Returns
    /// `None` if it is not hidden.
    pub fn show(&mut self, target: AnyWindowHandle) -> Option<WindowSwap> {
        let replacer = self.replacer_of(target)?;
        self.swap(target, replacer, false)
    }

    /// Records that `window` is hidden in the place `front` is in.
    pub fn displace(&mut self, window: AnyWindowHandle, front: AnyWindowHandle) -> WindowSwapId {
        let replacer = self.replacer_of(front).unwrap_or(front);
        self.forget(window);
        self.swap_count += 1;
        let swap = WindowSwapId(self.swap_count);
        if window != replacer {
            self.displaced.push(DisplacedWindow {
                window,
                replacer,
                swap,
            });
        }
        swap
    }

    /// The window that is shown in the place of `window`, if that one is hidden.
    pub fn replacer_of(&self, window: AnyWindowHandle) -> Option<AnyWindowHandle> {
        self.displaced
            .iter()
            .find(|displaced| displaced.window == window)
            .map(|displaced| displaced.replacer)
    }

    /// Whether `window` is still hidden because of the swap `id` and not in use again.
    pub fn is_displaced_by_swap(&self, window: AnyWindowHandle, id: WindowSwapId) -> bool {
        self.displaced
            .iter()
            .any(|displaced| displaced.window == window && displaced.swap == id)
    }

    /// The swap that hid `window`, if it is hidden.
    pub fn swap_of(&self, window: AnyWindowHandle) -> Option<WindowSwapId> {
        self.displaced
            .iter()
            .find(|displaced| displaced.window == window)
            .map(|displaced| displaced.swap)
    }

    /// Stops treating `window` as hidden, as when it closes or is on screen for another reason.
    pub fn forget(&mut self, window: AnyWindowHandle) {
        self.displaced
            .retain(|displaced| displaced.window != window);
    }

    /// The windows that are hidden in the place of `replacer`.
    pub fn displaced_by(
        &self,
        replacer: AnyWindowHandle,
    ) -> impl Iterator<Item = AnyWindowHandle> + '_ {
        self.displaced
            .iter()
            .filter(move |displaced| displaced.replacer == replacer)
            .map(|displaced| displaced.window)
    }

    /// The window that took the place of another one last, of those that are still in it.
    pub fn last_replacer(&self) -> Option<AnyWindowHandle> {
        self.displaced.last().map(|displaced| displaced.replacer)
    }

    /// Takes the windows out that are hidden in the place of `replacer`, which leaves it.
    pub fn take_displaced_by(&mut self, replacer: AnyWindowHandle) -> Vec<AnyWindowHandle> {
        self.displaced
            .extract_if(.., |displaced| displaced.replacer == replacer)
            .map(|displaced| displaced.window)
            .collect()
    }

    /// Adds the hidden windows to `stack`, the windows on screen from front to back, each right
    /// behind the window that replaced it.
    pub fn with_displaced_windows(&self, mut stack: Vec<AnyWindowHandle>) -> Vec<AnyWindowHandle> {
        for displaced in &self.displaced {
            if stack.contains(&displaced.window) {
                continue;
            }
            let index = stack
                .iter()
                .position(|window| *window == displaced.replacer)
                .map_or(stack.len(), |index| index + 1);
            stack.insert(index, displaced.window);
        }
        stack
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Empty, WindowHandle, WindowId};

    fn window(id: u64) -> AnyWindowHandle {
        WindowHandle::<Empty>::new(WindowId::from(id)).into()
    }

    #[test]
    fn two_windows_swap_back_and_forth() {
        let (editor, agents) = (window(1), window(2));
        let mut places = WindowPlaces::default();
        let first = places.swap(agents, editor, false).expect("a swap");
        assert_eq!(first.source, editor);
        assert!(first.takes_frame);
        assert_eq!(first.returning, []);
        assert_eq!(places.replacer_of(editor), Some(agents));
        assert!(places.is_displaced_by_swap(editor, first.id));

        let second = places.show(editor).expect("a swap");
        assert_eq!(second.source, agents);
        assert_eq!(places.replacer_of(editor), None);
        assert_eq!(places.replacer_of(agents), Some(editor));
        assert!(
            !places.is_displaced_by_swap(editor, first.id),
            "the first swap no longer hides the editor"
        );

        let third = places.swap(agents, editor, false).expect("a swap");
        assert!(!places.is_displaced_by_swap(editor, first.id));
        assert!(places.is_displaced_by_swap(editor, third.id));
        assert_eq!(places.last_replacer(), Some(agents));
        assert_eq!(places.show(agents), None, "it is on screen");
        assert_eq!(places.swap(agents, editor, false), None);
    }

    #[test]
    fn a_displaced_window_returns_when_its_replacer_leaves() {
        let (first, second, agents) = (window(1), window(2), window(3));
        let mut places = WindowPlaces::default();
        places.swap(agents, first, false);

        let moved = places.swap(agents, second, false).expect("a swap");
        assert_eq!(moved.source, second);
        assert_eq!(moved.returning, [(first, agents)]);
        assert_eq!(places.replacer_of(first), None);

        places.swap(first, second, false);
        assert_eq!(places.replacer_of(second), Some(agents), "still hidden");
        assert_eq!(places.replacer_of(first), None);

        let raised = places.swap(first, agents, true).expect("a swap");
        assert_eq!(raised.source, agents);
        assert!(!raised.takes_frame);
        assert_eq!(raised.returning, [(second, agents)]);
        assert_eq!(places.replacer_of(agents), Some(first));

        assert_eq!(places.take_displaced_by(first), [agents]);
        assert_eq!(places.replacer_of(agents), None);
    }

    #[test]
    fn hidden_windows_stay_in_the_window_stack() {
        let (first, second, agents, waiting) = (window(1), window(2), window(3), window(4));
        let mut places = WindowPlaces::default();
        places.swap(agents, first, false);
        assert_eq!(
            places.with_displaced_windows(vec![agents, second]),
            [agents, first, second]
        );
        assert_eq!(
            places.with_displaced_windows(vec![agents, second, first]),
            [agents, second, first],
            "a window that is not hidden yet is not listed twice"
        );
        assert_eq!(
            places.with_displaced_windows(vec![second]),
            [second, first],
            "its replacer is minimized"
        );

        places.displace(waiting, first);
        assert_eq!(places.replacer_of(waiting), Some(agents));
        places.forget(first);
        assert_eq!(
            places.with_displaced_windows(vec![agents, second]),
            [agents, waiting, second]
        );
    }
}
