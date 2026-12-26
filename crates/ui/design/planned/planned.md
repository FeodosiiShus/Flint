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

## Reading

For Markdown opened in the editor. The pictures: [dark](reading-page-dark.webp), [light](reading-page-light.webp), and the callouts: [dark](callout-dark.webp), [light](callout-light.webp). The measures will be in `src/styles/reading.rs`. Sizes of text grow with the preview's own font size.

| Part | Use | Look |
| --- | --- | --- |
| Column | `ReadingPage`, `READING_COLUMN_WIDTH` | at most 720 px, centred; 32 px beside the text, 16 px in a tab narrower than 560 px |
| Surface | `READING_SURFACE_OPACITY`, `GLASS_RADIUS_LARGE` | the editor's colour at 94 % behind the text, so a background picture stays beside it; in a wide tab a sheet with a radius of 12 px; no glass |
| Headings 1 to 6 | `READING_HEADING_SCALE`, `READING_HEADING_GAPS`, `READING_HEADING_BOTTOM` | 1.6, 1.33, 1.13, 1, 0.93 and 0.93 of the text, semibold, the last one muted; more room above than below; no lines |
| Text | `READING_LINE_HEIGHT`, `READING_BLOCK_GAP` | lines of 1.6, 14 px between blocks |
| Lists and tasks | `READING_LIST_GAP`, `READING_LIST_INDENT`, `Checkbox` | 6 px between items, 24 px indent |
| Code in a line | `InlineCode`, `inline_code_fill`, `INLINE_CODE_SCALE`, `INLINE_CODE_PADDING` | light fill of 9 %, 5 px at the sides, radius 4, 0.9 of the text; the same in a table and in a callout |
| Code block | `flat_card(GLASS_RADIUS_MEDIUM)`, `READING_BOX_PADDING` | darker, 12 px inside, scrolls sideways |
| Table | `READING_CELL_PADDING_X`, `READING_CELL_PADDING_Y`, `READING_CELL_MAX_WIDTH` | outline and lines between rows in `separator_color`, none between columns, no stripes; the heading has a fill of 6 % and is aligned like its column; text wraps at 320 px, code doesn't, and a table wider than the column scrolls inside it |
| Callout | `Callout` with `CalloutKind` | tinted 10 %, icon and kind in its colour, text in the normal colour |
| Quotation | `Quote` | fill of 6 %, muted text, no icon and no colour |
| Selected, found | `element_selection_background`, `search_match_background` | over the fill of code, tables and callouts, under the text |

The `markdown` crate also draws the conversation of the Agents window and the hints of the editor. **For the preview only:** column, surface, headings, distances, line height, table cells, `Callout` and `Quote` boxes. **For all three:** a table's heading is aligned like its column, which is a bug today, and the selection lies over the fill of code. The conversation keeps the look of `conversation.webp`.
