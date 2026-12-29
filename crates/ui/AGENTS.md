# Shared elements

Every button, field, menu, row and surface of the app comes from here. The design continues the pictures the user approved on 26 December 2026 (`crates/agents_window/design`, `crates/workspace/design`). If something here contradicts one of those pictures, the picture is right. For the two windows their own rules come first: `crates/agents_window/AGENTS.md` and `crates/workspace/AGENTS.md`.

## Find the design

- `design/elements.md`: which element to use for what, its sizes and its states.
- `design/elements/dark/<Element>.webp` and `design/elements/light/<Element>.webp`: how it looks, in every state. The pictures are drawn from the elements themselves, at scale 1.5. Divide what you measure in them by 1.5.
- `design/planned/planned.md`: samples whose elements are not in `ui` yet.
- `design/inventory.md`: where the app shows what, and what is still drawn by hand there.
- `design/refactoring.md`: the order in which the screens move to these elements. Take one area per pull request.

## Use an element

1. Look for it in `design/elements.md` and look at its picture.
2. Use it as it is. Choose between its styles and sizes; don't restyle it from outside.
3. If a state or a slot is missing, add it here, with an example in its preview, and use it from there.

Not allowed in a screen, that is in any crate outside `ui` and `ui_input`:

- a size, a radius, a shadow or a surface colour of its own. Take the constants and functions from `src/styles/`.
- `div().on_click(…)` as a button, a link, a row or a checkbox;
- `backdrop_blur`, or a question whether the element lies on glass;
- a spinner, an empty state, a badge or a field built from a `div`;
- a copy of an element that is almost right.

What only one screen has, such as the graph of the Git log or the text of the editor, stays in that screen. Its colours come from the theme and its sizes from `src/styles/`. The Agents window has a file for sizes that only it uses, `crates/agents_window/src/design.rs`.

## Rules of the look

- **Surfaces.** Navigation lies on the frame, content in islands. What the user acts on is lighter than what is behind it (`raised_card`, `field`), only code and output are darker (`flat_card`).
- **Floating surfaces** are menus, popovers, pickers, dialogs and notifications. In a dark theme they are solid (on macOS glass that is nearly solid), with an outline lighter than themselves (`surface_border`); windows with buttons are a shade darker (`dialog_fill`). In a light theme they are glass. Take them from `popup_surface`, `dialog_surface` and `balloon_surface`. Tooltips are opaque. Islands, rows, cards, fields and buttons are never glass: they are light fills that need no blur. A surface inside a glass surface has no second blur. With Reduce Transparency all of them are opaque, without any change in a screen.
- **Fills.** Under the mouse 6 %, open or selected 9 %, pressed 14 %, white in dark themes and black in light ones (`window_fills`). A selected row is a light fill, not a blue one. Blue (`text_accent`) is for the one main action, for a switch that is on, for links and for the focus.
- **Outlines.** Only floating surfaces, checkboxes, and cards that hold a field have one.
- **Text** is 13 px. Counts, folders, captions and hints are 12 px. Nothing is smaller. Headings are 14, 16, 18 or 22 px. Only what people read and write in the Agents window is 15 px.
- **Radii** are 4, 6, 8, 12 and 16 px (`GLASS_RADIUS_*`): a checkbox 4, a row 6, a button, field or tab 8, a menu 12, a dialog 16. The approved windows have three more: islands 10 (`IslandMetrics`), Search Everywhere 14 and the user's message in the Agents window 14 (`BUBBLE_RADIUS`). Don't use these for anything else.
- **Focus** by keyboard is a 2 px ring inside the edge of the control (`keyboard_focus_ring`), so it takes no room and nothing cuts it off. A click shows none.
- **Disabled** is the same shape with `text_disabled`. It never reacts to the mouse.
- **Errors** are said in words. Red alone is not enough.
- **Motion.** Fills fade in 90 ms, a toggle moves in 110 ms, surfaces come and go with `SurfaceMotion`. Only what works right now moves all the time. With Reduce Motion nothing moves.

## Speed

- Hover changes a colour, never a size, a border width or a neighbour. What shows on hover has its room from the start, with a gap to the text before it, which is cut off with an ellipsis if it is too long. It never covers text. The one exception is the close cross of a tab that isn't open, which lies over the end of the name (`TabCloseSlot`).
- Don't measure text, allocate or read settings per frame beyond what the element did before, and add no layer or blur. Floating surfaces are the only ones that blur.
- Nothing may get more than 3 % slower than on `main`. The workflow "Performance" reports that by itself after a push. Don't wait for it.

## Change or add an element

1. First the example in `Component::preview`, with all states. Mark an example with `.state(ExampleState::Hovered)`, `Pressed` or `Focused`: the picture is taken while the mouse or the keyboard really does that. Derive `RegisterComponent`, so that the element gets a picture.
2. Then the element. Sizes go into `src/styles/`, next to the others.
3. Draw the pictures and look at every one that changed, dark and light:
   ```sh
   UPDATE_DESIGN_PICTURES=Button,IconButton bash script/local-ci-tests -p ui --test design_pictures
   ```
   `all` draws every element. On Linux only: the pictures in the repository are drawn there, and CI compares them there. macOS draws the edges of letters differently.
4. Add the element to `design/elements.md` and commit the changed pictures together with the code.
5. If it replaces another element, move every use and delete the old one in the same pull request, or write into `design/refactoring.md` who still has to move.

If the test `elements_look_like_their_design_…` fails and you didn't want to change the look, fix the code, not the picture. The new picture and the marked differences are in `target/design-pictures/elements`.

Previews contain only made-up names, files and numbers.
