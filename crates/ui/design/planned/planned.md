# Planned

Samples that code can already follow. They are drawn from finished elements that come into `crates/ui` in the next pull requests. Each section and its pictures move to `elements.md` and `elements/` together with the elements.

## The title row of a session

| What | Use | Look |
| --- | --- | --- |
| What a window shows, in its title row | `RowTitle` | 32 px, 15 px semibold in the strong text colour, icon 18 px; gets as narrow as its icon |
| The actions of a window or a panel, in its title row | `ActionGroup` with `ActionGroupButton` | one light fill with a hairline and the light of glass along its upper edge, 32 px, radius 8; each action 32 × 28 px with an icon of 18 px; what is open has a fill; a line before the action that closes |
| Edge the user drags | `ResizeHandle` | 6 px to grab, a blue line of 2 px under the mouse and while dragged; at rest nothing, or a line of 1 px where nothing else separates the parts |

The pictures: [dark](title-row-dark.webp), [light](title-row-light.webp). From the left: the room for the window buttons of macOS (`TRAFFIC_LIGHT_PADDING`, on Ubuntu 8 px), the sidebar and plus buttons, `RowTitle` from the left edge of the content, at least `TITLE_ROW_MIN_GAP` of free room, and `ActionGroup` 8 px before the right edge.

- The row stays 40 px high (`title_bar_extent`), so that nothing jumps when `⌘I` changes the window. The parts are 32 px (`TITLE_ROW_ITEM_HEIGHT`).
- In a narrow window the free room shrinks first, to 24 px, then the title, with an ellipsis, down to its icon. The actions never shrink and never disappear.
- Everything between and around the parts moves the window and takes the double click. The title and the group stop the mouse, so that they don't.
- Without a session the title says so and the actions can't be used. They keep their places.
- The content below has an outline in `separator_color`, so that it ends clearly also over a background picture.
- The panel beside the conversation has its buttons at the right end of its row of tabs: expand (`Maximize`, when expanded `Minimize`), then close. The plus that finds a file stays after the last tab. All are 28 px (`tab_row_button`), close is a `CloseButton`.
