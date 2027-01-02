// Looks for the key of the model in what the workflow "Agent task" is about to upload: the repository is
// public, and so is every artifact of it. What gets uploaded is a copy that was made from the very bytes
// that were searched, because the originals can change at any time.
//
// Usage: node script/agent-scan.mjs <folder> <folder for the copy>, with the keys in OPENCODE_API_KEY,
// COMMAND_CODE_KEY and AI_GATEWAY_API_KEY. Without a
// clean copy it ends with an error, names the files and never shows the key.
import { closeSync, constants, fstatSync, lstatSync, mkdirSync, openSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { pathToFileURL } from "node:url";
import { inflateSync } from "node:zlib";

// The job log cuts long lines in the middle, so a part of the key counts too.
const PART = 16;
const BASE85 = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz!#$%&()*+-;<=>?@^_`{|}~";

export function providerKeys(env) {
  return ["OPENCODE_API_KEY", "COMMAND_CODE_KEY", "AI_GATEWAY_API_KEY"]
    .map((name) => (env?.[name] ?? "").trim())
    .filter(Boolean);
}

/** What to search for. Fails for a key that is missing, or so short that it says nothing. */
export function partsOf(key) {
  const trimmed = (key ?? "").trim();
  if (trimmed.length < 8) throw new Error("there is no key to search for, or it is too short");
  const length = Math.min(PART, trimmed.length);
  return Array.from({ length: trimmed.length - length + 1 }, (_, start) => Buffer.from(trimmed.slice(start, start + length)));
}

// The files that a patch holds as they are: "git format-patch --binary" compresses them.
// https://git-scm.com/docs/diff-format#generate_patch_text_with_p
function binaryContents(patch) {
  const contents = [];
  const lines = patch.toString("latin1").split("\n");
  for (let at = lines.indexOf("GIT binary patch"); at !== -1; at = lines.indexOf("GIT binary patch", at + 1)) {
    let line = at + 1;
    // One part for the new content and one for the old, each ends with an empty line.
    while (/^(literal|delta) \d+$/.test(lines[line])) {
      const bytes = [];
      for (line += 1; lines[line]; line += 1) bytes.push(decodeLine(lines[line]));
      contents.push(inflateSync(Buffer.concat(bytes)));
      line += 1;
    }
  }
  return contents;
}

// A line starts with the number of its bytes, A to Z for 1 to 26 and a to z for 27 to 52, and has five
// characters for every four of them.
function decodeLine(line) {
  const length = line.charCodeAt(0) - (line[0] >= "a" ? "a".charCodeAt(0) - 27 : "A".charCodeAt(0) - 1);
  const bytes = Buffer.alloc(Math.ceil(length / 4) * 4);
  if (length < 1 || length > 52 || line.length !== 1 + (bytes.length / 4) * 5) throw new Error("a binary patch can't be read");
  for (let group = 0; group * 4 < bytes.length; group += 1) {
    let value = 0;
    for (const character of line.slice(1 + group * 5, 6 + group * 5)) {
      const digit = BASE85.indexOf(character);
      if (digit === -1) throw new Error("a binary patch can't be read");
      value = value * 85 + digit;
    }
    bytes.writeUInt32BE(value, group * 4);
  }
  return bytes.subarray(0, length);
}

// Read once: these bytes are searched and these are copied. A link could point to anything.
function read(path) {
  const file = openSync(path, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
  try {
    if (!fstatSync(file).isFile()) throw new Error("it is not a file");
    return readFileSync(file);
  } finally {
    closeSync(file);
  }
}

/**
 * Copies files and folders of root into a new folder, and fails if one of them has the key or can't be searched.
 *
 * @returns the paths of the copies
 */
export function screen(root, names, destination, keys) {
  const available = (Array.isArray(keys) ? keys : []).map((key) => (key ?? "").trim()).filter(Boolean);
  if (available.length === 0) throw new Error("there is no key to search for, or it is too short");
  const parts = available.flatMap((key) => partsOf(key));
  const found = (bytes) => parts.some((part) => bytes.includes(part));
  const copies = [];
  const blocked = [];

  function copy(name) {
    // A name can hold the key as well, and a line break would end the message.
    if (found(Buffer.from(name))) return blocked.push("a file whose name has the key");
    const shown = JSON.stringify(name);
    try {
      const path = join(root, name);
      if (lstatSync(path).isDirectory()) {
        for (const entry of readdirSync(path)) copy(join(name, entry));
        return;
      }
      const bytes = read(path);
      const contents = name.endsWith(".patch") ? [bytes, ...binaryContents(bytes)] : [bytes];
      if (contents.some(found)) return blocked.push(`${shown} has the key or a part of it`);
      const target = join(destination, name);
      mkdirSync(dirname(target), { recursive: true });
      writeFileSync(target, bytes);
      copies.push(target);
    } catch (error) {
      // Not its message, which could quote the file.
      blocked.push(`${shown} can't be searched (${error.code ?? error.name})`);
    }
  }

  // What an earlier call left there wasn't searched by this one.
  rmSync(destination, { recursive: true, force: true });
  mkdirSync(destination, { recursive: true });
  for (const name of names) copy(name);
  if (blocked.length > 0) {
    rmSync(destination, { recursive: true, force: true });
    throw new Error(`Nothing is uploaded: ${blocked.join(", ")}.`);
  }
  return copies;
}

// Node names a module by its real path, also when it was started through a link.
if (process.argv[1] && import.meta.url === pathToFileURL(realpathSync(process.argv[1])).href) {
  const [folder, destination] = process.argv.slice(2);
  try {
    screen(folder, readdirSync(folder), destination, providerKeys(process.env));
  } catch (error) {
    console.log(`::error::${error.message}`);
    process.exit(1);
  }
}
