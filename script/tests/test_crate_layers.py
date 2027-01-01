import json
import subprocess
import unittest
from script_loader import SCRIPT_DIRECTORY

ROOT = SCRIPT_DIRECTORY.parent

# Layer 1..5, from the bottom up. A crate may depend (outside tests) only
# on its own layer or a lower one, and a layer-4 (feature) crate may not
# depend on another layer-4 crate.
#
#   1: leaves with no workspace dependencies: data types, wire formats,
#      proc-macros and tiny utilities (collections, path, proto, ...).
#   2: platform and infrastructure: gpui and its platform backends,
#      http, rpc, fs, git, rope/text, settings/theme plumbing, util.
#   3: core editor services and shared widgets: editor, language,
#      project, workspace, picker, search, ui, theme, extension host,
#      git_ui_core and the other building blocks several features share.
#   4: features: a user-facing panel, modal or tool built on layer 3
#      (file_finder, diagnostics, git_ui, project_panel, ...).
#   5: the app binary and its entry points (zed, cli, performance_checks).
#
# Dependencies that break the two rules today. This list may only get
# shorter: the test fails if an entry is gone but still listed, so a fix
# removes its entry in the same change. Entries are (dependent, dependency).
KNOWN_VIOLATIONS = {
    ("search_everywhere", "file_finder"),  # feature -> feature: file search helpers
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
