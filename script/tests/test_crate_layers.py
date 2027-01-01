import json
import subprocess
import unittest
from script_loader import SCRIPT_DIRECTORY

ROOT = SCRIPT_DIRECTORY.parent

# Layer 1..5, from the bottom up. A crate may depend (outside tests) only
# on its own layer or a lower one, and a layer-4 (feature) crate may not
# depend on another layer-4 crate.
#
#   5 App: zed, cli, performance_checks.
#   4 Features: agents_window, git_ui, search, project_panel,
#      command_palette, media_viewer, voice_input, ... A panel, dialog or
#      tool that the user opens is a feature, also when other features use
#      it; features must not know other features, except through a small
#      crate for the interface.
#   3 Interface: workspace, editor, ui, markdown, theme, picker, ...
#      A crate that only holds what several features share (such as
#      picker_preview or git_ui_core) is layer 3. Must not know features.
#   2 Domain: project, language, git, worktree, lsp, dap, task, ...
#      Must not know ui, editor, workspace, markdown or theme.
#   1 Base: util, path, collections, rope, sum_tree, gpui and its
#      platforms, ... Must not know anything above.
#
# A crate gets its layer by what it is, not by what it depends on today.
# Never choose a layer to avoid an entry in KNOWN_VIOLATIONS.
#
# Dependencies that break the two rules today. This list may only get
# shorter: the test fails if an entry is gone but still listed, so a fix
# removes its entry in the same change. Entries are (dependent, dependency).
KNOWN_VIOLATIONS = {
    ("agents_window", "media_viewer"),  # feature -> feature
    ("agents_window", "search"),  # feature -> feature
    ("agents_window", "voice_input"),  # feature -> feature
    ("file_finder", "open_path_prompt"),  # feature -> feature
    ("json_schema_store", "theme"),  # domain -> interface
    ("keymap_editor", "command_palette"),  # feature -> feature
    ("keymap_editor", "search"),  # feature -> feature
    ("language", "theme"),  # domain -> interface
    ("language_selector", "open_path_prompt"),  # feature -> feature
    ("project", "markdown"),  # domain -> interface
    ("search_everywhere", "command_palette"),  # feature -> feature
    ("search_everywhere", "file_finder"),  # feature -> feature
    ("search_everywhere", "project_symbols"),  # feature -> feature
    ("search_everywhere", "search"),  # feature -> feature
    ("settings_ui", "search"),  # feature -> feature
    ("task", "zed_actions"),  # domain -> interface
    ("terminal", "theme"),  # domain -> interface
    ("theme_extension", "theme"),  # domain -> interface
    ("theme_settings", "theme"),  # domain -> interface
    ("which_key", "command_palette"),  # feature -> feature
}


def workspace_packages():
    metadata = subprocess.check_output(
        ["cargo", "metadata", "--no-deps", "--format-version", "1"],
        cwd=ROOT,
        text=True,
    )
    parsed = json.loads(metadata)
    member_ids = set(parsed["workspace_members"])
    return [p for p in parsed["packages"] if p["id"] in member_ids]


def layers_of(packages):
    layers = {}
    for package in packages:
        flint = (package.get("metadata") or {}).get("flint") or {}
        layers[package["name"]] = flint.get("layer")
    return layers


def violations(packages):
    """Direct, non-dev dependency edges that break the layer rules."""
    layers = layers_of(packages)
    found = set()
    for package in packages:
        dependent = package["name"]
        dependent_layer = layers.get(dependent)
        if dependent_layer is None:
            continue
        for dependency in package["dependencies"]:
            # Dev-dependencies are exempt: tests may use anything.
            if dependency["kind"] == "dev":
                continue
            target = dependency["name"]
            if target not in layers or layers[target] is None:
                continue
            if layers[target] > dependent_layer:
                found.add((dependent, target))
            elif dependent_layer == 4 and layers[target] == 4:
                found.add((dependent, target))
    return found


class CrateLayersTest(unittest.TestCase):
    def test_every_member_has_a_layer_between_1_and_5(self):
        problems = []
        for package in workspace_packages():
            flint = (package.get("metadata") or {}).get("flint") or {}
            layer = flint.get("layer")
            if not isinstance(layer, int) or isinstance(layer, bool) or not 1 <= layer <= 5:
                problems.append(
                    f"{package['name']}: layer is {layer!r}, expected an integer 1..5 "
                    f"under [package.metadata.flint] in {package['manifest_path']}"
                )
        self.assertEqual(problems, [])

    def test_no_dependency_on_a_higher_layer_or_feature_on_feature(self):
        packages = workspace_packages()
        layers = layers_of(packages)
        found = violations(packages)
        unexpected = found - KNOWN_VIOLATIONS
        problems = [
            f"{dependent} (layer {layers[dependent]}) -> {target} "
            f"(layer {layers[target]}): forbidden dependency"
            for dependent, target in sorted(unexpected)
        ]
        self.assertEqual(problems, [], "\n".join(problems) or "unexpected layer violations")

    def test_known_violations_are_still_present(self):
        found = violations(workspace_packages())
        gone = KNOWN_VIOLATIONS - found
        problems = [
            f"{dependent} -> {target}: KNOWN_VIOLATIONS entry is stale; "
            f"remove it from the list in test_crate_layers.py"
            for dependent, target in sorted(gone)
        ]
        self.assertEqual(problems, [], "\n".join(problems) or "stale known violations")


if __name__ == "__main__":
    unittest.main()
