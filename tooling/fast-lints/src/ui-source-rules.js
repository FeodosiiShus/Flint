// Keeps every crate on the standard components of `crates/ui`: a hand-made close button or floating
// surface anywhere in the sources of the app is reported with its file and line. A rule or a list of
// exceptions can change without any source changing, so every run reads the whole tree.
import { readdir, readFile, stat } from "node:fs/promises";
import path from "node:path";

const SOURCES = "crates";

/** Close glyphs that are status icons, not buttons. */
const CLOSE_GLYPH_ALLOWLIST = new Map([
  ["crates/ui/src/components/button/close_button.rs", "the standard close button itself"],
  ["crates/ui/src/components/indicator.rs", "an error indicator glyph"],
  ["crates/ui/src/components/ai/thread_item.rs", "a failed-thread status glyph"],
  ["crates/editor/src/items.rs", "a deleted-file status glyph in the tab"],
  ["crates/icons/src/icons.rs", "the icon names themselves"],
]);

/** Dialogs whose title and buttons live in their own content instead of a header row. */
const HEADERLESS_DIALOGS = new Map([
  [
    "crates/git_ui/src/commit_modal/render.rs",
    "IntelliJ's commit card keeps the branch, the hints and the buttons in its own footer",
  ],
]);

/**
 * Hand-built buttons that are themselves reusable components with IntelliJ metrics of their own;
 * every other button is built from `crates/ui`, so buttons look and behave the same everywhere.
 */
const BUTTON_COMPONENT_ALLOWLIST = new Map([
  ["crates/workspace/src/tool_window_bar.rs", "the search field and the Tool windows button of the sidebar"],
  ["crates/title_bar/src/toolbar_widgets.rs", "the main toolbar widgets and search field"],
  ["crates/settings_controls/src/number_field.rs", "the number field's stepper arrows"],
  ["crates/settings_ui/src/settings_ui.rs", "the focus ring around a standard DialogButton"],
  ["crates/gpui/src/_accessibility.rs", "GPUI's accessibility documentation"],
  ["crates/gpui/examples/a11y.rs", "a GPUI example"],
]);

/**
 * The few places that choose other colours on glass, which a surface's transparent fills cannot
 * express; every other component is written as if its panel were opaque.
 */
const GLASS_AWARE_COMPONENT_ALLOWLIST = new Map([
  [
    "crates/background_image/src/background_image.rs",
    "a picture painted over glass would cover the blur, so this one place skips it and no panel has to know",
  ],
  [
    "crates/git_ui/src/git_log/commit_table.rs",
    "a highlighted row keeps its colour at a lower opacity on glass instead of vanishing",
  ],
  ["crates/workspace/src/dock.rs", "a test panel records whether it was drawn on glass"],
  [
    "crates/editor/src/element/header.rs",
    "sticky lines cover the text under them, with the island in a docked editor and with the editor's own fills elsewhere",
  ],
]);

const isStandardComponentSource = (file) => file.startsWith("crates/ui/");
const isComponentOrFramework = (file) => isStandardComponentSource(file) || file.startsWith("crates/gpui/");

function offsetsOf(text, pattern) {
  const offsets = [];
  for (let offset = text.indexOf(pattern); offset !== -1; offset = text.indexOf(pattern, offset + pattern.length)) {
    offsets.push(offset);
  }
  return offsets;
}

function findingsOf(text, patterns, messageFor) {
  return patterns.flatMap((pattern) =>
    offsetsOf(text, pattern).map((offset) => ({ offset, message: messageFor(pattern) })),
  );
}

/** The text of the call that starts with the `(` at `open`, up to the matching `)`. */
function callArguments(text, open) {
  let depth = 0;
  for (let index = open; index < text.length; index += 1) {
    if (text[index] === "(") {
      depth += 1;
    } else if (text[index] === ")") {
      depth -= 1;
      if (depth === 0) {
        return text.slice(open, index + 1);
      }
    }
  }
  return text.slice(open);
}

/** The arguments of the innermost call that encloses `offset`, or the rest of the statement. */
function enclosingCall(text, offset) {
  let depth = 0;
  for (let index = offset - 1; index >= 0; index -= 1) {
    const character = text[index];
    if (character === ")") {
      depth += 1;
    } else if (character === "(") {
      if (depth === 0) {
        return callArguments(text, index);
      }
      depth -= 1;
    } else if ((character === ";" || character === "{") && depth === 0) {
      break;
    }
  }
  const end = text.indexOf(";", offset);
  return text.slice(offset, end === -1 ? text.length : end);
}

function closeGlyphButtons(text) {
  const buttons = offsetsOf(text, "IconButton::new(")
    .filter((offset) => callArguments(text, offset + "IconButton::new".length).includes("IconName::Close"))
    .map((offset) => ({ offset, message: "builds an IconButton with a close glyph; use ui::CloseButton" }));
  const glyphs = findingsOf(
    text,
    ["IconName::CloseSmallHovered", "IconName::CloseSmall", "Icon::new(IconName::Close)"],
    (glyph) => `draws its own close glyph (${glyph}); use ui::CloseButton`,
  );
  return [...buttons, ...glyphs];
}

function endSlotDialogButtons(text) {
  return offsetsOf(text, "ModalFooter::new()")
    .filter((offset) => {
      const footer = enclosingCall(text, offset);
      return footer.includes(".end_slot(") && footer.includes("DialogButton::new(");
    })
    .map((offset) => ({ offset, message: "puts its dialog buttons in end_slot; add each with end_button" }));
}

function headerlessDialog(text) {
  const offset = text.indexOf(".dialog_surface(");
  if (offset === -1 || text.includes("ModalHeader::new()")) {
    return [];
  }
  return [
    { offset, message: "draws a dialog without ModalHeader; its title and close button must be the standard ones" },
  ];
}

const RULES = [
  {
    id: "ui-close-button",
    isAllowed: (file) => CLOSE_GLYPH_ALLOWLIST.has(file),
    find: closeGlyphButtons,
  },
  {
    id: "ui-glass-surface",
    isAllowed: isComponentOrFramework,
    find: (text) =>
      findingsOf(
        text,
        [".backdrop_blur(", "glass_material("],
        (helper) =>
          `builds its own glass with ${helper}..); use popup_surface, dialog_surface, balloon_surface or frame_glass_layer`,
      ),
  },
  { id: "ui-dialog-footer", isAllowed: isStandardComponentSource, find: endSlotDialogButtons },
  {
    id: "ui-dialog-header",
    isAllowed: (file) => isStandardComponentSource(file) || HEADERLESS_DIALOGS.has(file),
    find: headerlessDialog,
  },
  {
    id: "ui-button",
    isAllowed: (file) => isStandardComponentSource(file) || BUTTON_COMPONENT_ALLOWLIST.has(file),
    find: (text) =>
      findingsOf(
        text,
        ["role(Role::Button)"],
        () =>
          "makes its own button; use ui::Button, IconButton, DialogButton or ButtonLike so it looks and behaves like every other button",
      ),
  },
  {
    id: "ui-glass-branch",
    isAllowed: (file) => isComponentOrFramework(file) || GLASS_AWARE_COMPONENT_ALLOWLIST.has(file),
    find: (text) =>
      findingsOf(
        text,
        ["on_glass_surface(", "content_background("],
        (helper) =>
          `asks whether it lies on glass with ${helper}..); a surface makes the fills of its content transparent and image layers skip glass, so write the component as if its panel were opaque`,
      ),
  },
];

function sourceProblems(file, text) {
  const problems = RULES.filter((rule) => !rule.isAllowed(file)).flatMap((rule) =>
    rule
      .find(text)
      .map(({ offset, message }) => `${file}:${text.slice(0, offset).split("\n").length}: ${rule.id}: ${message}`),
  );
  return [...new Set(problems)];
}

const unreadable = (file, error) => `ui-source-rules: cannot read ${file}: ${error.message}`;

async function fileProblems(root, file) {
  try {
    const bytes = await readFile(path.join(root, file));
    return sourceProblems(file, new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes));
  } catch (error) {
    return [unreadable(file, error)];
  }
}

async function entryProblems(root, directory, name) {
  const file = `${directory}/${name}`;
  let stats;
  try {
    stats = await stat(path.join(root, file));
  } catch (error) {
    return [unreadable(file, error)];
  }
  if (stats.isDirectory()) {
    return name === "target" || name.startsWith(".") ? [] : directoryProblems(root, file);
  }
  return name.endsWith(".rs") ? fileProblems(root, file) : [];
}

// One entry after another: thousands of files opened at once run out of file descriptors.
async function directoryProblems(root, directory) {
  let names;
  try {
    names = await readdir(path.join(root, directory));
  } catch (error) {
    return [unreadable(directory, error)];
  }
  const problems = [];
  for (const name of names.sort()) {
    problems.push(...(await entryProblems(root, directory, name)));
  }
  return problems;
}

export async function uiSourceProblems(root) {
  return directoryProblems(root, SOURCES);
}
