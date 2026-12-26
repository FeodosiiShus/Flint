# Elements

What to use for what. The pictures are in [`elements/dark`](elements/dark) and [`elements/light`](elements/light), one per element, with all states. The rules behind them are in [`../AGENTS.md`](../AGENTS.md).

**Group** says which pull request of the design brings the element to this description. Until it is merged, the element works but its picture still shows the look of before. "Done" elements already match.

## Surfaces

| What | Use | Look | Group |
| --- | --- | --- | --- |
| Content of a window | `island` | radius 10, 6 px between islands | done |
| Card the user acts on | `raised_card` | white 6 % (light: black 4 %), 1 px outline, radius 8 to 16 | done |
| Code and output | `flat_card` | darker than its background, radius 8, no outline | done |
| Menu, popover, picker | `popup_surface` | glass: blur 20, half of `elevated_surface` over it, 1 px outline, radius 12, shadow | done |
| Dialog | `dialog_surface` | the same glass, radius 16, 480, 540 or 720 px wide, 32 px to the window's edges | done |
| Notification | `balloon_surface` | the same glass, radius 12, 360 px wide | done |
| Tooltip | `tooltip_surface` | opaque, radius 8 | 1 |
| Header over scrolling content | `bar_surface` | glass without outline and shadow | done |

## Buttons

| What | Use | Look | Group |
| --- | --- | --- | --- |
| The main action of a dialog or a card, one per surface | `Button` with `ButtonStyle::Primary` | blue, white text, 28 px, radius 8, 14 px at the sides | 1 |
| Other actions beside it | `ButtonStyle::Secondary` | light fill of 9 %, no outline | 1 |
| Deletes or discards something for good | `ButtonStyle::Danger` | red text on a red fill of 14 % | 1 |
| Everything else, also "Cancel" beside a main action in a card | `ButtonStyle::Ghost` | muted text, light fill under the mouse | 1 |
| Icon in a toolbar or a row | `IconButton` | 22 px box, 16 px icon, radius 6 | 1 |
| Icon at the end of a row of tabs | `tab_row_button` | 28 px box, radius 8 | done |
| Round button of a message field | `RoundButton` | 28 px circle: blue to send, light fill to stop | 1 |
| Button at the foot of a sidebar | `SidebarButton` | 32 px, radius 8, icon, text, a number at the right | 1 |
| Close | `CloseButton` | 20 px circle, in tabs and fields 16 px | done |
| One of a few, always visible | `ToggleButtonGroup` | one light field of 28 px, the chosen part has a fill | 1 |
| An action and its variants | `SplitButton` | two parts with 1 px between them | 1 |
| Address or page to open | `ButtonLink` | `text_accent`, underlined under the mouse, an arrow if it leaves the app | 1 |
| Copy something | `CopyButton` | icon, a check mark for 2 seconds | 1 |

A button that waits for its own action shows `Spinner` in place of its icon and keeps its width.

## Input

| What | Use | Look | Group |
| --- | --- | --- | --- |
| One line of text | `InputField` | 28 px, radius 8, light fill of 6 %, no outline; focus is a 2 px ring; an error has a red outline and its words under it | 2 |
| Search or filter | `InputField` with `search()` | the same with a magnifier, a cross once there is text, and options at the right; 30 px in a sidebar, 46 px in Search Everywhere | 2 |
| Several lines | `InputField` with `lines(…)` | the same, grows to its limit and then scrolls | 2 |
| Number | `NumberField` | an `InputField` with − and + | 2 |
| Yes or no, in a form | `Checkbox` | 16 px, radius 4, 1 px outline; blue with a white mark when on | 2 |
| Yes or no, takes effect at once | `Switch` | 26 × 16 px, blue when on | 2 |
| One of a few, with explanations | `Radio` | 16 px circle, blue with a white dot when chosen | 2 |
| One of many | `DropdownMenu` | looks like a field with a chevron, opens a menu as wide as itself | 2 |
| Choice that needs a picture or a sentence | `ChoiceCard` | `raised_card`, the chosen one with a blue outline | 2 |

## Navigation and lists

| What | Use | Look | Group |
| --- | --- | --- | --- |
| Tab of a project, a file or a terminal | `PillTab` | 28 px, radius 8, light fill when open. The close cross always has its room, so a long name ends before it | `claude/tab-close-room` |
| Row that holds the tabs of a pane | `TabBar` | 40 px, no line under it | 3 |
| Tab of a side or a dialog | `SideTab` | bare word, 14 px apart, strong when open | done |
| Row of a list | `ListItem` | 28 px, in a sidebar 24 px, radius 6, 8 px to the edges | 3 |
| Row of a tree | `ListItem` with `indent_level` and `toggle` | 16 px per level | 3 |
| Heading of a part of a list | `ListSubHeader` | 12 px, muted, no line | 3 |
| Fold | `Disclosure` | chevron of 16 px that turns | 3 |
| Table | `Table` | rows of 28 px, muted heading of 12 px, lines only under the heading | 3 |
| Edge the user drags | `ResizeHandle` | 1 px line, 5 px to grab, blue while dragged | 3 |
| Scrollbar | `Scrollbars` | 6 px, shows while scrolling as the system does | 3 |
| Line between parts | `Divider` | 1 px `border_variant` | 3 |

## Floating

| What | Use | Look | Group |
| --- | --- | --- | --- |
| Menu | `ContextMenu` in a `PopoverMenu` or `right_click_menu` | rows of 28 px, radius 6, 6 px to the edges, keys at the right in placeholder colour | 4 |
| Free content beside a control | `Popover` | 12 px inside | 4 |
| Dialog | `Modal` with `ModalHeader`, `Section` and `ModalFooter` | title 13 px semibold, 12 px inside, buttons at the right, the main one last | 4 |
| Question with two or three answers | `AlertModal` | 480 px, the icon beside the title | 4 |
| Notification | `Balloon` | icon, title, text, at most two actions | 4 |
| Hint for a control | `Tooltip` | 13 px, keys after the text, explanation of 12 px under it, at most 250 px wide | 4 |

## State

| What | Use | Look | Group |
| --- | --- | --- | --- |
| Works, no end in sight | `Spinner` | ring of 14 px, one turn per second | 5 |
| An agent works in a folder | `ActivityIndicator` | the snake | done |
| Works, end known | `ProgressBar`, in a row `CircularProgress` | 4 px, blue | 5 |
| Content isn't there yet | `LoadingGate` | nothing for a moment, then `Spinner` | 5 |
| Nothing to show | `EmptyState` | icon of 24 px, a sentence, a second one in muted text, one action, centred | 5 |
| Failed to load | `EmptyState` with `error()` | the same with the warning icon and "Try again" | 5 |
| Note on top of content | `Banner` | radius 8, fill of 10 % in the colour of its severity, icon, text, actions at the right | 5 |
| Small fact beside a name | `Chip` | 18 px, radius 4, 12 px text, light fill | 5 |
| Number beside a name | `Label` of 12 px, for errors in red | no fill; `SideTab` and `SidebarButton` draw it themselves | done |
| Added and removed lines | `DiffStat` | `+12 −3`, 12 px, green and red | 5 |
| Dot | `Indicator` | 6 px | 5 |
| Keys | `KeyBinding`, with words `KeybindingHint` | 12 px, placeholder colour, no boxes | 5 |

## Going away

| Element | Replaced by | Why |
| --- | --- | --- |
| `DialogButton` | `Button` | the same button with other names for its styles |
| `ButtonStyle::Filled`, `Tinted`, `Outlined`, `OutlinedGhost`, `OutlinedCustom`, `Subtle`, `Transparent` | `Primary`, `Secondary`, `Danger`, `Ghost` | seven styles for four meanings |
| `Tab` | `PillTab` | the look of before; `TabBar` stays as the row that holds the tabs |
| `Facepile` | nothing | only the theme preview uses it |
| `TreeViewItem` | `ListItem` | nothing uses it |
| today's `Callout` | `Banner` | nothing uses it; the name goes to the callouts of Markdown, see `planned/planned.md` |
| `CountBadge` | `Label` | nothing uses it, numbers have no fill |
| `SpinnerLabel` | `Spinner` | nothing uses it |
