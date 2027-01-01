import { existsSync, readFileSync } from "node:fs";
import path from "node:path";

export function manifestRoots(manifest) {
  let parsed = null;
  try {
    parsed = Bun.TOML.parse(readFileSync(manifest, "utf8"));
  } catch {
    parsed = null;
  }
  if (parsed === null || typeof parsed !== "object") {
    return [];
  }
  const manifestDir = path.dirname(manifest);
  const roots = [];
  const add = (target) => roots.push(path.resolve(manifestDir, target));
  if (parsed.package !== undefined || parsed.lib !== undefined || parsed.bin !== undefined) {
    add("src/lib.rs");
    add("src/main.rs");
    add("build.rs");
  }
  if (parsed.lib && typeof parsed.lib.path === "string") {
    add(parsed.lib.path);
  }
  for (const kind of ["bin", "test", "bench", "example"]) {
    const entries = Array.isArray(parsed[kind]) ? parsed[kind] : [];
    for (const entry of entries) {
      if (entry && typeof entry.path === "string") {
        add(entry.path);
      }
    }
  }
  add("build.rs");
  return roots;
}

export function createCrateRoots(rootAbs) {
  const manifestCache = new Map();
  const rootsCache = new Map();

  function nearestManifest(directory) {
    let current = path.resolve(directory);
    while (true) {
      if (manifestCache.has(current)) {
        return manifestCache.get(current);
      }
      const candidate = path.join(current, "Cargo.toml");
      if (existsSync(candidate)) {
        manifestCache.set(current, candidate);
        return candidate;
      }
      if (current === rootAbs) {
        manifestCache.set(current, null);
        return null;
      }
      const parent = path.dirname(current);
      if (parent === current) {
        manifestCache.set(current, null);
        return null;
      }
      current = parent;
    }
  }

  function crateRootsForDirectory(directory) {
    const absoluteDirectory = path.resolve(directory);
    if (rootsCache.has(absoluteDirectory)) {
      return rootsCache.get(absoluteDirectory);
    }
    const roots = new Set();
    const manifest = nearestManifest(absoluteDirectory);
    if (manifest !== null) {
      for (const rootFile of manifestRoots(manifest)) {
        roots.add(rootFile);
      }
    }
    for (const name of ["lib.rs", "main.rs", "build.rs"]) {
      roots.add(path.join(absoluteDirectory, name));
    }
    rootsCache.set(absoluteDirectory, roots);
    return roots;
  }

  function isCrateRootFile(absolutePath) {
    const resolved = path.resolve(absolutePath);
    const base = path.basename(resolved);
    if (base === "lib.rs" || base === "main.rs" || base === "build.rs") {
      return true;
    }
    const directory = path.dirname(resolved);
    if (crateRootsForDirectory(directory).has(resolved)) {
      return true;
    }
    const manifest = nearestManifest(directory);
    if (manifest === null) {
      return false;
    }
    const relative = path.relative(path.dirname(manifest), resolved).split(path.sep);
    return relative[0] === "tests" && (relative.length === 2 || (relative.length === 3 && relative[2] === "main.rs"));
  }

  function crateRootFilesInDirectory(directory) {
    const absoluteDirectory = path.resolve(directory);
    const files = [];
    for (const candidate of crateRootsForDirectory(absoluteDirectory)) {
      if (path.dirname(candidate) === absoluteDirectory && existsSync(candidate)) {
        files.push(candidate);
      }
    }
    return files;
  }

  return { nearestManifest, crateRootsForDirectory, isCrateRootFile, crateRootFilesInDirectory };
}
