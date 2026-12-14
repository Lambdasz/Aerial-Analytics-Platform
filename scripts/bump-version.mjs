#!/usr/bin/env node
// Sets the app version everywhere it is written, in one step.
//
//   npm run version:bump -- <version|major|minor|patch> ["release note"]
//
// Updates package.json, package-lock.json, src-tauri/tauri.conf.json,
// src-tauri/Cargo.toml, src-tauri/Cargo.lock and the version badge in
// docs/huggingface-org-card.md. With a release note it also adds a <release>
// entry to the AppStream metainfo. Every file is checked before any is
// written, so a failed run changes nothing. It never commits or tags.

import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const METAINFO = "packaging/linux/io.github.Lambdasz.Aerial-Analytics-Platform.metainfo.xml";
const SEMVER = /^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/;

const fail = (message) => {
  console.error(`bump-version: ${message}`);
  process.exit(1);
};

const escapeRegExp = (text) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
const escapeXml = (text) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

const nextVersion = (current, request) => {
  if (SEMVER.test(request)) return request;
  const [major, minor, patch] = current.split("-")[0].split(".").map(Number);
  switch (request) {
    case "major":
      return `${major + 1}.0.0`;
    case "minor":
      return `${major}.${minor + 1}.0`;
    case "patch":
      return `${major}.${minor}.${patch + 1}`;
    default:
      return fail(`"${request}" is not a version (x.y.z) or major/minor/patch`);
  }
};

// Compares the x.y.z part of two versions by number (so 2.10.0 > 2.9.6).
const compareCore = (a, b) => {
  const parts = (v) => v.split("-")[0].split(".").map(Number);
  const [pa, pb] = [parts(a), parts(b)];
  for (let i = 0; i < 3; i += 1) if (pa[i] !== pb[i]) return pa[i] - pb[i];
  return 0;
};

const localDate = () => {
  const now = new Date();
  const pad = (n) => String(n).padStart(2, "0");
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
};

// One edit: in `file`, the text matched by `pattern` (which must occur exactly
// once) is replaced by `replacement`.
const versionEdits = (from, to) => {
  const old = escapeRegExp(from);
  return [
    { file: "package.json", pattern: new RegExp(`^(  "version": ")${old}(")`, "m") },
    { file: "package-lock.json", pattern: new RegExp(`^(  "version": ")${old}(")`, "m") },
    {
      file: "package-lock.json",
      pattern: new RegExp(
        `^(    "": \\{\\n      "name": "aerial-analytics-platform",\\n      "version": ")${old}(")`,
        "m",
      ),
    },
    { file: "src-tauri/tauri.conf.json", pattern: new RegExp(`^(  "version": ")${old}(")`, "m") },
    {
      file: "src-tauri/Cargo.toml",
      pattern: new RegExp(
        `^(\\[package\\]\\nname = "aerial-analytics-platform"\\nversion = ")${old}(")`,
        "m",
      ),
    },
    {
      file: "src-tauri/Cargo.lock",
      pattern: new RegExp(`^(name = "aerial-analytics-platform"\\nversion = ")${old}(")`, "m"),
    },
    {
      file: "docs/huggingface-org-card.md",
      pattern: new RegExp(`(Aerial%20Analytics%20Platform-v)${old}(-)`),
    },
  ].map((edit) => ({ ...edit, replacement: `$1${to}$2` }));
};

const releaseEdit = (version, note) => ({
  file: METAINFO,
  pattern: /^( *)<releases>\n/m,
  replacement:
    `$1<releases>\n` +
    `$1  <release version="${version}" date="${localDate()}">\n` +
    `$1    <description>\n` +
    `$1      <p>${escapeXml(note)}</p>\n` +
    `$1    </description>\n` +
    `$1  </release>\n`,
});

const [request, note] = process.argv.slice(2);
if (!request) {
  fail('usage: npm run version:bump -- <x.y.z|major|minor|patch> ["release note"]');
}

const current = JSON.parse(readFileSync(join(root, "package.json"), "utf8")).version;
const target = nextVersion(current, request);
if (compareCore(target, current) < 0) fail(`${target} is older than the current ${current}`);
if (target === current) fail(`the version is already ${current}`);

const metainfo = readFileSync(join(root, METAINFO), "utf8");
if (metainfo.includes(`<release version="${target}"`)) {
  fail(`${METAINFO} already has a release entry for ${target}`);
}

const edits = [...versionEdits(current, target), ...(note ? [releaseEdit(target, note)] : [])];

// Apply every edit in memory first; write only when all of them matched.
const contents = new Map();
for (const { file, pattern, replacement } of edits) {
  const text = contents.get(file) ?? readFileSync(join(root, file), "utf8");
  const hits = text.match(new RegExp(pattern.source, `${pattern.flags}g`))?.length ?? 0;
  if (hits !== 1) {
    fail(
      `expected one match in ${file} for version ${current}, found ${hits}; nothing was changed`,
    );
  }
  contents.set(file, text.replace(pattern, replacement));
}
for (const [file, text] of contents) writeFileSync(join(root, file), text);

console.log(`Version ${current} -> ${target}`);
for (const file of contents.keys()) console.log(`  updated ${file}`);
if (!note) {
  console.log(`\nNo release note given, so ${METAINFO} was not changed.`);
  console.log("Add a <release> entry there by hand before a stable release.");
}
console.log(`\nNext: review with "git diff", then commit and tag v${target} yourself.`);
