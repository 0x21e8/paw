#!/usr/bin/env node

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const args = process.argv.slice(2);
const changedFiles = [];
let staged = false;
let useWorkingTree = false;

for (let i = 0; i < args.length; i += 1) {
  const arg = args[i];
  if (arg === "--staged") {
    staged = true;
    continue;
  }
  if (arg === "--working-tree") {
    useWorkingTree = true;
    continue;
  }
  if (arg === "--files") {
    changedFiles.push(...args.slice(i + 1));
    break;
  }
}

function readGitChangedFiles() {
  const diffArgs = staged
    ? ["diff", "--cached", "--name-only", "--diff-filter=ACMR"]
    : ["diff", "--name-only", "--diff-filter=ACMR"];
  try {
    const output = execFileSync("git", diffArgs, { encoding: "utf8" });
    return output
      .split("\n")
      .map((line) => line.trim())
      .filter(Boolean);
  } catch {
    return [];
  }
}

const effectiveChangedFiles =
  changedFiles.length > 0 ? changedFiles : readGitChangedFiles();
if (effectiveChangedFiles.length === 0) {
  process.exit(0);
}

const rustImpact = effectiveChangedFiles.some((file) =>
  /^(src|tests)\/.*\.rs$/.test(file) ||
  file === "Cargo.toml" ||
  file === "Cargo.lock" ||
  file === "agent-wallet.did" ||
  file === "scripts/generate-candid.sh"
);

if (!rustImpact) {
  process.exit(0);
}

const testMapPath = path.join(".ark", "index", "test_map.json");
if (!fs.existsSync(testMapPath)) {
  process.exit(0);
}

let parsed;
try {
  parsed = JSON.parse(fs.readFileSync(testMapPath, "utf8"));
} catch {
  process.exit(0);
}

const tests = Array.isArray(parsed.tests) ? parsed.tests : [];
const changedSet = new Set(effectiveChangedFiles);
const selected = new Set();
const rustTestFiles = new Set();
const isIntegrationEntrypoint = (file) => /^tests\/[^/]+\.rs$/.test(file);
const sharedSupportChanged = effectiveChangedFiles.some((file) =>
  file.startsWith("tests/support/")
);

for (const test of tests) {
  const file = typeof test.file === "string" ? test.file : "";
  if (!isIntegrationEntrypoint(file)) {
    continue;
  }
  rustTestFiles.add(file);

  if (changedSet.has(file)) {
    selected.add(file);
    continue;
  }

  const filesTouched = Array.isArray(test.files_touched) ? test.files_touched : [];
  if (filesTouched.some((item) => changedSet.has(item))) {
    selected.add(file);
  }
}

const stopwords = new Set([
  "api",
  "config",
  "domain",
  "dto",
  "guards",
  "lib",
  "main",
  "mod",
  "request",
  "service",
  "src",
  "state",
  "store",
]);

const candidateTests = [...rustTestFiles];
if (sharedSupportChanged) {
  for (const testFile of candidateTests) {
    selected.add(testFile);
  }
}
const rustSourceFiles = effectiveChangedFiles.filter(
  (file) => file.startsWith("src/") && file.endsWith(".rs")
);

for (const sourceFile of rustSourceFiles) {
  const stem = path.basename(sourceFile, ".rs").toLowerCase();
  const tokens = new Set([
    stem,
    ...stem.split(/[^a-z0-9]+/).filter(Boolean),
  ]);

  for (const token of tokens) {
    if (token.length < 4 || stopwords.has(token)) {
      continue;
    }
    for (const testFile of candidateTests) {
      const testStem = path.basename(testFile, ".rs").toLowerCase();
      if (testStem.includes(token)) {
        selected.add(testFile);
      }
    }
  }
}

const output = [...selected].sort();
for (const entry of output) {
  process.stdout.write(`${entry}\n`);
}

if (useWorkingTree) {
  // Parsed for symmetry with --staged; no-op.
}
