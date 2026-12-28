import { existsSync, readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { createCrateRoots } from "./crate-roots.js";
import { parseRustModuleInfo } from "./module-declarations.js";

function readText(absolutePath) {
  try {
    return readFileSync(absolutePath, "utf8");
  } catch {
    return null;
  }
}

function fileInfo(context, absolutePath) {
  if (context.infoCache.has(absolutePath)) return context.infoCache.get(absolutePath);
  const source = readText(absolutePath);
  const info = source === null ? null : parseRustModuleInfo(source);
  context.infoCache.set(absolutePath, info);
  return info;
}

function listRsFiles(context, directory) {
  if (context.dirCache.has(directory)) return context.dirCache.get(directory);
  let entries = [];
  try {
    entries = readdirSync(directory, { withFileTypes: true })
      .filter((entry) => entry.isFile() && entry.name.endsWith(".rs"))
      .map((entry) => path.join(directory, entry.name))
      .sort();
  } catch {
    entries = [];
  }
  context.dirCache.set(directory, entries);
  return entries;
}

function isOutsideRoot(rootAbs, directory) {
  return directory !== rootAbs && !directory.startsWith(`${rootAbs}${path.sep}`);
}

function sourceMentionCandidates(context, targetAbs) {
  const targetDirectory = path.dirname(targetAbs);
  const targetStem = path.basename(targetAbs).replace(/\.rs$/, "");
  const candidates = new Set();
  for (const directory of new Set([targetDirectory, path.dirname(targetDirectory)])) {
    if (isOutsideRoot(context.rootAbs, directory)) continue;
    for (const file of listRsFiles(context, directory)) {
      if (file === targetAbs) continue;
      const source = readText(file);
      if (source !== null && source.includes(targetStem)) candidates.add(file);
    }
  }
  return candidates;
}

function ancestorCandidates(context, targetAbs) {
  const candidates = new Set();
  for (let directory = path.dirname(targetAbs); ; directory = path.dirname(directory)) {
    for (const rootFile of context.crateRoots.crateRootFilesInDirectory(directory)) {
      if (rootFile !== targetAbs) candidates.add(rootFile);
    }
    const relative = path.relative(directory, targetAbs);
    const parts = relative.split(path.sep);
    if (!relative.startsWith("..") && !path.isAbsolute(relative) && parts.length > 1) {
      const first = parts[0].endsWith(".rs") ? parts[0].slice(0, -3) : parts[0];
      for (const candidate of [path.join(directory, `${first}.rs`), path.join(directory, first, "mod.rs")]) {
        if (candidate !== targetAbs && existsSync(candidate)) candidates.add(candidate);
      }
    }
    if (directory === context.rootAbs) break;
    if (path.dirname(directory) === directory) break;
  }
  return candidates;
}

function candidateParentFiles(context, targetAbs) {
  const candidates = sourceMentionCandidates(context, targetAbs);
  for (const candidate of ancestorCandidates(context, targetAbs)) candidates.add(candidate);
  return [...candidates].filter((file) => file !== targetAbs && existsSync(file));
}

function declarationTargets(context, parentAbs, declaration) {
  const parentDirectory = path.dirname(parentAbs);
  const parentBase = path.basename(parentAbs);
  const parentStem = parentBase.endsWith(".rs") ? parentBase.slice(0, -3) : parentBase;
  const modRs = context.crateRoots.isCrateRootFile(parentAbs) || parentBase === "mod.rs";
  if (declaration.pathAttr !== null) {
    let base = parentDirectory;
    if (declaration.inlineNames.length > 0) {
      base = path.join(modRs ? parentDirectory : path.join(parentDirectory, parentStem), ...declaration.inlineNames);
    }
    return [path.resolve(base, declaration.pathAttr)];
  }
  const base = modRs ? parentDirectory : path.join(parentDirectory, parentStem);
  const moduleDirectory = declaration.inlineNames.length === 0 ? base : path.join(base, ...declaration.inlineNames);
  return [
    path.resolve(moduleDirectory, `${declaration.name}.rs`),
    path.resolve(moduleDirectory, declaration.name, "mod.rs"),
  ];
}

function hasTestParentDeclaration(context, resolved, visiting) {
  for (const parent of candidateParentFiles(context, resolved)) {
    const parentInfo = fileInfo(context, parent);
    if (parentInfo === null) continue;
    for (const declaration of parentInfo.declarations) {
      const targets = declarationTargets(context, parent, declaration);
      if (!targets.some((target) => path.resolve(target) === resolved)) continue;
      if (declaration.cfgTest || parentInfo.fileCfgTest || isTestModuleFileInner(context, parent, visiting))
        return true;
    }
  }
  return false;
}

function isTestModuleFileInner(context, absolutePath, visiting) {
  const resolved = path.resolve(absolutePath);
  if (context.testCache.has(resolved)) return context.testCache.get(resolved);
  if (visiting.has(resolved)) return false;
  const info = fileInfo(context, resolved);
  if (info !== null && info.fileCfgTest) {
    context.testCache.set(resolved, true);
    return true;
  }
  if (context.crateRoots.isCrateRootFile(resolved)) {
    context.testCache.set(resolved, false);
    return false;
  }
  visiting.add(resolved);
  try {
    if (hasTestParentDeclaration(context, resolved, visiting)) {
      context.testCache.set(resolved, true);
      return true;
    }
  } finally {
    visiting.delete(resolved);
  }
  context.testCache.set(resolved, false);
  return false;
}

function createContext(root) {
  const rootAbs = path.resolve(root);
  return {
    rootAbs,
    crateRoots: createCrateRoots(rootAbs),
    infoCache: new Map(),
    testCache: new Map(),
    dirCache: new Map(),
  };
}

export function createModuleTestResolver(root) {
  const context = createContext(root);
  return {
    isTestModuleFile(absolutePath) {
      return isTestModuleFileInner(context, absolutePath, new Set());
    },
  };
}
