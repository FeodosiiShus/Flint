import json
import subprocess
import tomllib
import unittest
from pathlib import Path

from script_loader import SCRIPT_DIRECTORY

ROOT = SCRIPT_DIRECTORY.parent

# Crates that still have a `src/lib.rs` instead of `[lib] path = "src/<crate>.rs"`.
# There are nine of them today, more than a few, so this list is documentation
# rather than a check: it records the violations without failing on them.
LIB_RS_CRATES = {
    "gpui_util",
    "languages",
    "perf",
    "release_channel",
    "snippet_provider",
    "sqlez",
    "zed_actions",
    "ztracing",
    "ztracing_macro",
}


def workspace_packages():
    metadata = subprocess.check_output(
        ["cargo", "metadata", "--no-deps", "--format-version", "1"],
        cwd=ROOT,
        text=True,
    )
    packages = json.loads(metadata)["packages"]
    return [p for p in packages if p["name"] != "lints"]


def load_clippy_toml(path):
    return tomllib.loads(path.read_text())


class WorkspaceLintsTest(unittest.TestCase):
    def test_every_member_uses_workspace_lints(self):
        problems = []
        for package in workspace_packages():
            manifest = Path(package["manifest_path"])
            data = tomllib.loads(manifest.read_text())
            lints = data.get("lints", {})
            if lints.get("workspace") is not True:
                problems.append(f"{package['name']}: no `lints.workspace = true`")
            own = set(lints) - {"workspace"}
            if own:
                problems.append(
                    f"{package['name']}: own [lints] table ({', '.join(sorted(own))})"
                )
        self.assertEqual(problems, [])

    def test_lib_rs_violations_are_the_known_ones(self):
        found = {
            package["name"]
            for package in workspace_packages()
            if (Path(package["manifest_path"]).parent / "src" / "lib.rs").exists()
        }
        self.assertEqual(found, LIB_RS_CRATES)

    def test_clippy_tomls_share_thresholds_and_entries(self):
        root = load_clippy_toml(ROOT / "clippy.toml")
        git = load_clippy_toml(ROOT / "crates" / "git" / "clippy.toml")
        thresholds = {
            "allow-unwrap-in-tests",
            "allow-panic-in-tests",
            "allow-indexing-slicing-in-tests",
            "excessive-nesting-threshold",
            "too-many-lines-threshold",
        }
        for key in thresholds:
            self.assertEqual(root.get(key), git.get(key), key)
        common = set(root) & set(git)
        for key in common - {"disallowed-methods"}:
            self.assertEqual(root.get(key), git.get(key), key)
        root_methods = {m["path"]: m for m in root.get("disallowed-methods", [])}
        git_methods = {m["path"]: m for m in git.get("disallowed-methods", [])}
        for path, entry in root_methods.items():
            self.assertEqual(git_methods.get(path), entry, path)

    def test_claude_md_only_imports_agents_md(self):
        problems = []
        for agents in sorted(ROOT.rglob("AGENTS.md")):
            if "target" in agents.parts:
                continue
            claude = agents.parent / "CLAUDE.md"
            if not claude.exists():
                problems.append(f"{claude.relative_to(ROOT)}: missing")
            elif claude.read_text().strip() != "@AGENTS.md":
                problems.append(f"{claude.relative_to(ROOT)}: not only `@AGENTS.md`")
        self.assertEqual(problems, [])

    def test_every_agent_skill_is_linked_in_claude_skills(self):
        problems = []
        agents_skills = ROOT / ".agents" / "skills"
        claude_skills = ROOT / ".claude" / "skills"
        for skill in sorted(agents_skills.iterdir()):
            if not skill.is_dir():
                continue
            link = claude_skills / skill.name
            if not link.is_symlink():
                problems.append(f"{skill.name}: no link in .claude/skills")
            elif link.resolve() != skill.resolve():
                problems.append(f"{skill.name}: link points elsewhere")
        self.assertEqual(problems, [])


if __name__ == "__main__":
    unittest.main()
