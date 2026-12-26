#!/usr/bin/env bash
# Gives the run a copy of the code without the instructions that this suite tests.
set -eu
repository="$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"
git -C "$repository" archive HEAD -- Cargo.toml clippy.toml tooling script/clippy .github/workflows/checks.yml .github/workflows/run-checks.yml | tar -x
