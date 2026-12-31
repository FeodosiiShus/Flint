import { expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { rmSync, symlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { createRepo } from "../support/repo.js";

function check(repo, ...args) {
  const script = join(repo.root, "tooling/fast-lints/bin/check.js");
  const result = spawnSync(process.execPath, ["--no-install", script, ...args], {
    cwd: repo.root,
    encoding: "utf8",
    input: "",
  });
  return { status: result.status, stderr: result.stderr ?? "" };
}

/** `path:line: rule` of every finding of the rules for the sources of the app. */
function findings({ stderr }) {
  const found = [...stderr.matchAll(/^(\S+:\d+: ui-[a-z-]+): /gm)].map(([, finding]) => finding);
  return [...new Set(found)].sort();
}

/** Runs `fn` with a repository that has these files committed, so that no diff names them. */
function withRepo(files, fn) {
  const repo = createRepo();
  try {
    for (const [path, content] of Object.entries(files)) {
      repo.write(path, content);
    }
    repo.commit();
    fn(repo);
  } finally {
    repo.remove();
  }
}

const inFunction = (...lines) => `// Кириллица 🙂\nfn render() {\n${lines.map((line) => `    ${line}\n`).join("")}}\n`;

// Every violation stands in line 3.
const RULES = [
  {
    rule: "ui-close-button",
    violations: [
      inFunction('IconButton::new(("close", index(0)), IconName::Close);'),
      inFunction("Icon::new(IconName::CloseSmall);"),
      inFunction("vec![Icon::new(IconName::Close)];"),
      inFunction("let icon = IconName::CloseSmallHovered;"),
    ],
    allowed: {
      "crates/panel/src/panel.rs": inFunction('IconButton::new("open", IconName::Plus);', "close(IconName::Close);"),
      "crates/editor/src/items.rs": inFunction("Icon::new(IconName::Close);"),
    },
  },
  {
    rule: "ui-glass-surface",
    violations: [inFunction("div().backdrop_blur(radius);"), inFunction("glass_material(cx);")],
    allowed: {
      "crates/ui/src/surface.rs": inFunction("glass_material(cx);"),
      "crates/gpui/src/window.rs": inFunction("div().backdrop_blur(radius);"),
    },
  },
  {
    rule: "ui-dialog-footer",
    violations: [
      inFunction('ModalFooter::new().end_slot(row(DialogButton::new("ok")));'),
      inFunction('footer(ModalFooter::new().end_slot(DialogButton::new(("ok", 1))));'),
    ],
    allowed: {
      "crates/panel/src/panel.rs": inFunction(
        'ModalFooter::new().end_button(DialogButton::new("ok"));',
        'ModalFooter::new().end_slot(Label::new("ok"));',
        'DialogButton::new("elsewhere");',
      ),
      "crates/ui/src/modal.rs": inFunction('ModalFooter::new().end_slot(DialogButton::new("ok"));'),
    },
  },
  {
    rule: "ui-dialog-header",
    violations: [inFunction("v_flex().dialog_surface(cx).dialog_surface(cx);")],
    allowed: {
      "crates/panel/src/panel.rs": inFunction("v_flex().dialog_surface(cx).child(ModalHeader::new());"),
      "crates/git_ui/src/commit_modal/render.rs": inFunction("v_flex().dialog_surface(cx);"),
      "crates/ui/src/modal.rs": inFunction("v_flex().dialog_surface(cx);"),
    },
  },
  {
    rule: "ui-button",
    violations: [inFunction("div().role(Role::Button);"), inFunction("vec![div().role(Role::Button)];")],
    allowed: {
      "crates/ui/src/button.rs": inFunction("div().role(Role::Button);"),
      "crates/gpui/examples/a11y.rs": inFunction("div().role(Role::Button);"),
      "crates/panel/src/panel.rs": inFunction("div().role(Role::Tab);"),
    },
  },
  {
    rule: "ui-glass-branch",
    violations: [inFunction("if on_glass_surface(cx) {}"), inFunction("let fill = content_background(cx);")],
    allowed: {
      "crates/workspace/src/dock.rs": inFunction("on_glass_surface(cx);"),
      "crates/ui/src/surface.rs": inFunction("content_background(cx);"),
      "crates/gpui/src/window.rs": inFunction("content_background(cx);"),
    },
  },
];

test.each(RULES)("$rule finds violations in untouched files", ({ rule, violations }) => {
  const paths = violations.map((_, index) => `crates/panel/src/violation_${index}.rs`);
  withRepo(Object.fromEntries(violations.map((content, index) => [paths[index], content])), (repo) => {
    const result = check(repo);
    expect(result.status).toBe(2);
    expect(findings(result)).toEqual(paths.map((path) => `${path}:3: ${rule}`));
  });
});

test.each(RULES)("$rule accepts what is allowed", ({ allowed }) => {
  withRepo(allowed, (repo) => {
    expect(check(repo)).toEqual({ status: 0, stderr: "" });
  });
});

const BUTTON = inFunction("div().role(Role::Button);");

test("additions, edits, renames and deletions are judged", () => {
  const files = {
    "crates/panel/src/panel.rs": inFunction("div();"),
    "crates/gpui/examples/a11y.rs": BUTTON,
  };
  withRepo(files, (repo) => {
    repo.write("crates/panel/src/added.rs", BUTTON);
    expect(findings(check(repo, "HEAD"))).toEqual(["crates/panel/src/added.rs:3: ui-button"]);
    rmSync(join(repo.root, "crates/panel/src/added.rs"));

    repo.write("crates/panel/src/panel.rs", BUTTON);
    expect(findings(check(repo, "HEAD"))).toEqual(["crates/panel/src/panel.rs:3: ui-button"]);
    repo.write("crates/panel/src/panel.rs", inFunction("div();"));

    repo.git("mv", "crates/gpui/examples/a11y.rs", "crates/panel/src/moved.rs");
    expect(findings(check(repo, "HEAD"))).toEqual(["crates/panel/src/moved.rs:3: ui-button"]);

    repo.git("rm", "-q", "-f", "crates/panel/src/moved.rs");
    expect(check(repo, "HEAD")).toEqual({ status: 0, stderr: "" });
  });
});

test("build output and hidden folders are not sources", () => {
  withRepo({}, (repo) => {
    repo.write("crates/panel/target/debug/out.rs", BUTTON);
    repo.write("crates/panel/.cache/copy.rs", BUTTON);
    expect(check(repo)).toEqual({ status: 0, stderr: "" });
  });
});

test.each([
  ["a file that isn't UTF-8", (path) => writeFileSync(`${path}.rs`, Buffer.from([0xff, 0xfe, 0x0a]))],
  ["a link to a missing file", (path) => symlinkSync("missing.rs", `${path}.rs`)],
  ["a folder that can't be opened", (path) => symlinkSync("broken", path)],
])("%s fails the check", (_, create) => {
  withRepo({}, (repo) => {
    create(join(repo.root, "crates/broken"));
    const result = check(repo);
    expect(result.status).toBe(2);
    expect(result.stderr).toContain("ui-source-rules: cannot read crates/broken");
  });
});

test("a repository without the sources fails the check", () => {
  withRepo({}, (repo) => {
    rmSync(join(repo.root, "crates"), { recursive: true });
    const result = check(repo);
    expect(result.status).toBe(2);
    expect(result.stderr).toContain("ui-source-rules: cannot read crates");
  });
});
