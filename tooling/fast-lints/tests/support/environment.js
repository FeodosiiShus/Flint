import { mkdtempSync, rmSync, symlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

/** Calls `fn` with an environment in which git is the only installed program. */
export function withOnlyGit(fn) {
  const home = mkdtempSync(join(tmpdir(), "fast lints home "));
  try {
    symlinkSync(Bun.which("git"), join(home, "git"));
    return fn({ HOME: home, PATH: home });
  } finally {
    rmSync(home, { recursive: true, force: true });
  }
}
