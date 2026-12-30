# Elements

What to use for what. The pictures are in [`elements/dark`](elements/dark) and [`elements/light`](elements/light), one per element, with all states. The rules behind them are in [`../AGENTS.md`](../AGENTS.md).

**Group** says which pull request of the design brings the element to this description. Until it is merged, the element works but its picture still shows the look of before. "Done" elements already match.

## Surfaces

| What | Use | Look | Group |
| --- | --- | --- | --- |
| Content of a window | `island`; `outlined_island` below a title row | radius 10, 6 px between islands; the second has its 1 px edge in `separator_color` | done |
| Card the user acts on | `raised_card` | white 6 % (light: black 4 %), 1 px outline, radius 8 to 16 | done |
| Code and output | `flat_card` | darker than its background, radius 8, no outline | done |
| Menu, popover, picker | `popup_surface` | on macOS: glass, blur 40 with 42 % of it in dark themes and 50 % in light ones; on Linux: translucent in light themes and solid `elevated_surface` in dark themes. 1 px outline, radius 12, shadow | done |
| Dialog | `dialog_surface` | the same surface, in a dark theme filled with `background`, radius 16, 480, 540 or 720 px wide, 32 px to the window's edges | done |
| Notification | `balloon_surface` | the same surface, radius 12, 360 px wide | done |
| Tooltip | `tooltip_surface` | opaque, radius 8 | done |
| Header over scrolling content | `bar_surface` | glass, blur 20 with 60 % of it in both themes, without outline and shadow | done |

## Buttons

| What | Use | Look | Group |
| --- | --- | --- | --- |
| The main action of a dialog or a card, one per surface | `Button` with `ButtonStyle::Primary` | blue, white text, 28 px, radius 8, 14 px at the sides | done |
| Other actions beside it | `ButtonStyle::Secondary` | light fill of 9 %, no outline | done |
| Deletes or discards something for good | `ButtonStyle::Danger` | red text on a red fill of 14 % | done |
| Everything else, also "Cancel" beside a main action in a card | `ButtonStyle::Ghost` | no fill, a light one under the mouse | done |
| Icon in a toolbar or a row | `IconButton` | 22 px box, 16 px icon, radius 6 | done |
| Icon at the end of a row of tabs | `tab_row_button` | 28 px box, radius 8 | done |
| Round button of a message field | `RoundButton` | 28 px circle: blue to send, light fill to stop | done |
| Button at the foot of a sidebar | `SidebarButton` | 32 px, radius 8, icon, text, a number at the right | done |
| Close | `CloseButton` | 20 px circle, in tabs and fields 16 px | done |
| One of a few, always visible | `ToggleButtonGroup` | one light field of 28 px, the chosen part has a fill | done |
| An action and its variants | `SplitButton` | one light fill with a short line between the parts | done |
| Address or page to open | `ButtonLink` | `link_color`, an arrow if it leaves the app | done |
| Copy something | `CopyButton` | icon, a check mark for 2 seconds | done |

A button that waits for its own action shows `Spinner` in place of its icon and keeps its width. Without an icon the ring stands in place of the text, in the middle, and the text stays the name for screen readers.

## Input

| What | Use | Look | Group |
| --- | --- | --- | --- |
| One line of text | `InputField` | 28 px, radius 8, light fill of 6 %, no outline; focus is a 2 px ring; an error has a red outline and its words under it | 2 |
| Search or filter | `InputField` with `search()` | the same with a magnifier, a cross once there is text, and options at the right; 30 px in a sidebar, 46 px in Search Everywhere | 2 |
| Several lines | `InputField` with `lines(…)` | the same, grows to its limit and then scrolls | 2 |
| Number | `NumberField` | an `InputField` with − and + | 2 |
| Yes or no, in a form | `Checkbox` | 16 px, radius 4, 1 px outline; blue with a white mark when on | done |
| Yes or no, takes effect at once | `Switch` | 26 × 16 px, blue when on | done |
| One of a few, with explanations | `Radio` | 16 px circle, blue with a white dot when chosen | done |
| One of many | `DropdownMenu` | looks like a field with a chevron, opens a menu as wide as itself | 2 |
| Choice that needs a picture or a sentence | `ChoiceCard` | `raised_card`, radius 12, the chosen one with a blue outline and a faint blue fill | done |

## Navigation and lists

| What | Use | Look | Group |
| --- | --- | --- | --- |
| Tab of a project, a file or a terminal | `PillTab` | 28 px, radius 8, light fill when open. Only the open tab keeps room for the close cross | done |
| What a window shows, in its title row | `RowTitle` | 32 px, 13 px in the strong text colour, icon 16 px; an optional small muted detail after the title, which yields only when the title has no room left; gets as narrow as its icon | done |
| The actions of a window or a panel, in its title row | `ActionGroup` with `ActionGroupButton` | plain icons 4 px apart, without a frame; each action 28 × 28 px with an icon of 16 px; what is open has a fill | done |
| Row that holds the tabs of a pane | `TabBar` | 40 px, no line under it | done |
| Tab of a side or a dialog | `SideTab` | bare word, 14 px apart, strong when open, muted under the mouse | done |
| Row of a list | `ListItem` | 28 px, or dense, 24 px; radius 6, 8 px to the edges; with `tab_index` the keyboard reaches it | done |
| Row of a tree | `ListItem` with `indent_level` and `toggle` | 16 px per level; `leaf()` keeps the room of the chevron | done |
| Heading of a part of a list, of a whole list | `ListSubHeader`, `ListHeader` | 12 px, muted, no line | done |
| Fold | `Disclosure` | chevron of 16 px that turns | done |
| Table | `Table` | rows of 28 px, muted heading of 12 px, lines only under the heading | done |
| Edge the user drags | `ResizeHandle` | 6 px to grab, a blue line of 2 px under the mouse and while dragged; at rest nothing, or a line of 1 px where nothing else separates the parts | done |
| Scrollbar | `Scrollbars` | 6 px, shows while scrolling as the system does | done |
| Line between parts | `Divider` | 1 px `separator_color`, which also shows on the frame of a light theme | done |

### The height of a row

| Height | `ListItemSpacing` | Where |
| --- | --- | --- |
| 28 px | `Dense`, or `Sparse` for content of several lines | pickers, dialogs, lists in an island |
| 24 px | `ExtraDense`, or `ListItem::dense` | the rows of a sidebar (project tree, changes), completions and code actions of the editor, Show Usages, suggestions of the message field |

Both have the same fills: 6 % under the mouse, 9 % selected, 14 % pressed. The rows of menus have them too.

### The title row of a session

The picture is `RowTitle.webp`. From the left: the room for the window buttons of macOS (`TRAFFIC_LIGHT_PADDING`, on Ubuntu 8 px), the sidebar and plus buttons, `RowTitle` from the left edge of the content, at least `TITLE_ROW_MIN_GAP` of free room, and `ActionGroup` 12 px before the right edge.

- The row stays 40 px high (`title_bar_extent`), so that nothing jumps when `⌘I` changes the window. The parts are 32 px (`TITLE_ROW_ITEM_HEIGHT`).
- In a narrow window the free room shrinks first, to 24 px, then the title, with an ellipsis, down to its icon. The actions never shrink and never disappear.
- Everything between and around the parts moves the window and takes the double click. The title and the group stop the mouse, so that they don't.
- Without a session the title says so and the actions can't be used. They keep their places.
- The content below has an outline in `separator_color`, so that it ends clearly also over a background picture.
- The panel beside the conversation has its buttons at the right end of its row of tabs: expand (`Maximize`, when expanded `Minimize`), then close. The plus that finds a file stays after the last tab. All are 28 px (`tab_row_button`), close is a `CloseButton`.

## Floating

| What | Use | Look | Group |
| --- | --- | --- | --- |
| Menu | `ContextMenu` in a `PopoverMenu` or `right_click_menu` | rows of 28 px, radius 6, 6 px to the edges, muted icons, keys at the right in placeholder colour; a text that is cut off is whole in a tooltip | done |
| Free content beside a control | `Popover` | 12 px inside; `for_list()` for a list whose rows reach its edges | done |
| Dialog | `Modal` with `ModalHeader`, `Section` and `ModalFooter` | 480, 540 or 720 px wide, 12 px inside, title 13 px semibold, 8 px between buttons, the main one last | done |
| Question with two or three answers | `AlertModal` | 480 px, the 16 px icon before the title | done |
| Notification | `Balloon` | 360 px, 12 px inside, icon, title, text, at most two actions | done |
| Hint for a control | `Tooltip` | 13 px, keys after the text, explanation of 12 px under it, at most 250 px wide | done |

## State

| What | Use | Look | Group |
| --- | --- | --- | --- |
| Works, no end in sight | `Spinner` | ring of 14 px, one turn per second | done |
| An agent works in a folder | `ActivityIndicator` | the snake | done |
| Works, end known | `ProgressBar`, in a row `CircularProgress` | 4 px, blue, empty while nothing is done, red over its limit; the ring has a line of 2 px | done |
| Works, in place of a bar | `ProgressBar::indeterminate` | the same bar, a blue piece runs through it from left to right; with Reduce Motion the whole bar is a muted blue | done |
| Content isn't there yet | `LoadingGate` | nothing for a moment, then `Spinner` | done |
| Nothing to show | `EmptyState` | icon of 24 px, a sentence, a second one in muted text, one action, centred | done |
| Failed to load | `EmptyState` with `error()` | the same with the warning icon and "Try again" | done |
| Note on top of content | `Banner` | radius 8, fill of 10 % in the colour of its severity, icon, text, actions at the right as buttons of 28 px, on a second line if there is no room; 12 px at both sides | done |
| Small fact beside a name | `Chip` | 18 px, radius 4, 12 px text, light fill, no outline; `monospace()` for a hash or code; only a branch in the Git graph has one, in its colour | done |
| Number beside a name | `Label` of 12 px, for errors in red | no fill; `SideTab` and `SidebarButton` draw it themselves | done |
| Added and removed lines | `DiffStat` | `+12 −3`, 12 px, green and red | done |
| Dot | `Indicator` | 6 px | done |
| Keys | `KeyBinding`, with words `KeybindingHint` | 12 px, placeholder colour, no boxes; on a selected row the muted text colour in light themes and the text colour in dark themes, with Reduce Transparency the text colour; `ListItem` sees to it, and `row_content` in a row drawn by hand | done |

## Going away

| Element | Replaced by | Why |
| --- | --- | --- |
| `DialogButton` | `Button` | the same button with other names for its styles |
| `ButtonStyle::Filled`, `Outlined`, `OutlinedGhost`, `Tinted(Error)`, `Subtle` and others | `Primary`, `Secondary`, `Danger`, `Ghost` | older names; they already look like the new ones |
| `Tab` | `PillTab` | the look of before; `TabBar` stays as the row that holds the tabs |
| `Facepile` | nothing | only the theme preview uses it |
| `TreeViewItem` | `ListItem` | nothing uses it |
| today's `Callout` | `Banner` | nothing uses it; the name goes to the callouts of Markdown, see `planned/planned.md` |
| `CountBadge` | `Label` | nothing uses it, numbers have no fill |
