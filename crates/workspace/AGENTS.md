# Editor window

The user approved this design from pictures on 26 December 2026. The editor window and the Agents window take each other's place on `⌘I`, so both have one shell: the same title row, the same sidebar on the frame, the same search field in the same place. Keep it when you add a feature or fix a bug. Change something described here only when the user asks for exactly that, and then change this file and the tests in the same pull request.

The approved pictures are in `design/`: `editor.webp` (the window as a project opens), `editor-panels.webp` (Changes and the open bottom side) and `editor-parts.webp` (parts and states). Look at them before you change how something looks, and compare your result with them. They show a window of 1512×945 at scale 1.5, so divide every size measured on them by 1.5. **Fix the code or an old test so that it fits them. Don't change the design to make a test pass.**

## Shell

- Navigation lies on the frame, content lies in islands. The tree and the list of changes have no island. The editor is one island, the open bottom side a second one, 6 px below. Islands have a radius of 10 px and 6 px to the edges of the window.
- Title row, 40 px: the sidebar button, the project tabs from the left edge of the editor on, and at the right the branch with its incoming and outgoing commits, or `Version Control` outside Git. No outlines, no separators.
- A project tab is a project or a worktree of one, not an agent session. While an agent works in that folder it shows the snake (`ActivityIndicator`). No ring or other spinner.
- Text is 13 px; counts, folders, labels and breadcrumbs are 12 px. What is open or selected has a light fill, white at 9 %, under the mouse 6 %, in light themes black.

## Sidebar

- 260 px wide: the search field (30 px), the left tool windows as text tabs (`Project`, `Changes 5`), the content, and at the foot the button `Tool windows`.
- Rows of the tree are 24 px high, 13 px text, 16 px per level. The state is the colour of the name. The selected row has a light fill with a radius of 6 px that ends 8 px before the edges.
- Select Opened File, Expand All and Collapse All show only while the mouse is over the sidebar.
- While the sidebar is hidden, the search field and the `Tool windows` button are icons in the title row.

## Tool windows

- There are no icon bars at the edges. Each side shows one tool window at a time, so the tool windows are the text tabs of their side. Left: `Project`, `Changes`. Bottom: `Terminal`, `Search`, `Problems`, `Git`, `Services`. A side at the right gets the same tabs.
- The bottom side is closed by default and opens only with `Tool windows` or a key. The button shows the tool window that was open last, the first time Terminal, and closes the side again.
- The button is 32 px high, radius 8, icon 16 px, with a light fill while the bottom side is open. Its red number counts the errors in the project; `Problems 2` shows it too.
- No buttons in the row of the bottom tabs. The tabs of the window itself (terminals, File and Project, Log and Console) follow after a thin line, only when there is more than one.

## Editor

- File tabs are 28 px high in a row of 40 px: icon and name, a light fill on the open one. No blue outline and no line under the row. The cross shows on the open file tab and under the mouse. Only the open file tab keeps room for it. On every other tab of a file or project it lies over the end of the name, on the tab's fill with a soft edge, as far from the edge as on the open tab (`TabCloseSlot`), so neither the tab nor its neighbours move under the mouse. A project tab never keeps room. The dot of unsaved changes and the pin keep theirs. Test files keep a faint green.
- Code keeps its font, size and colours, and the background picture stays as strong behind it. Line numbers, the right margin and hints are faint.
- In the gutter breakpoints and run buttons stand before the line numbers. By default there are no indent guides, and the scrollbar follows the system, so a resting window shows none.
- File icons are the design's marks (`TS`, `JS`, `#`, `Y`) where it has one. Breadcrumbs at the bottom name symbols without `#` or `fn`.
- Breadcrumbs are 12 px, at the bottom of the editor's island, without a line above them.
- Search Everywhere has a radius of 14 px, a field of 46 px, results of 30 px and the same text tabs under the field.

## Nothing may get lost

All keys stay. The menu of a former bar icon (move to another side, hide) is on the tab. `⋯` after the tabs holds what is hidden or doesn't fit. The header buttons (new terminal, split, full size, hide) are in the right-click menu of the row.

## Speed and no flicker

The user requires that the design costs no speed and that nothing flickers.

- No scenario of the workflow "Performance" is more than 3 % slower than on `main`, and the numbers in `crates/performance_checks/tests/frames.rs` don't grow. The workflow reports that by itself after a push; don't wait for it.
- Every opening, closing and switching has a test that it is done in one frame, such as `left_tool_windows_open_and_close_in_one_frame` in `crates/zed/src/zed/design_tests.rs`.
- No measuring, allocating or reading of settings per frame beyond what `main` does, and no extra blurs or layers. `cx.notify` only on a real change of state.
- Hover changes no size and moves no neighbour. Buttons that show on hover keep their place from the start; the close cross of a tab is the exception, it lies over the name.

## Shared parts

Both windows take these from `ui`; don't write a size or a surface colour of your own into a view.

- Sizes: `ui/src/styles/window_shell.rs` (`SIDEBAR_WIDTH`, `SIDEBAR_INSET`, `SEARCH_FIELD_HEIGHT`, `SIDEBAR_BUTTON_HEIGHT`, `SIDEBAR_BUTTON_RADIUS`, `SELECTED_ROW_RADIUS`, `TAB_ROW_HEIGHT`, `PILL_TAB_*`, `SIDE_TAB_GAP`).
- Surfaces: `window_fills` (the light fill of open and hovered), `light_fills`, `light_fill`, `field`, `raised_card`, `raised_fill`, in the same file. Islands: `island` and `IslandMetrics`.
- Tabs: `SideTab` (the text tabs of a side and of Search Everywhere) and `PillTab` (tabs of projects and files), in `ui/src/components/shell_tabs.rs`.
- Title row: its height comes from `platform_title_bar::title_bar_extent`.
