import test from "node:test";
import assert from "node:assert/strict";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const testDir = path.dirname(fileURLToPath(import.meta.url));
const sdkRoot = path.resolve(testDir, "..");
const canonicalCliPath = path.join(sdkRoot, "dist/src/agent-wallet-cli.js");

function runCanonicalCli(args = []) {
  return spawnSync(process.execPath, [canonicalCliPath, ...args], {
    cwd: sdkRoot,
    encoding: "utf8",
    env: process.env,
  });
}

function parseSingleJsonLine(text, label) {
  const trimmed = text.trim();
  assert.notEqual(trimmed, "", `${label}: expected one JSON line`);
  return JSON.parse(trimmed);
}

function assertCommonEnvelopeFields(envelope, expectedOk, expectedCommand) {
  assert.equal(envelope.schemaVersion, "aw-cli.v1");
  assert.equal(envelope.ok, expectedOk);
  assert.equal(envelope.command, expectedCommand);
  assert.equal(typeof envelope.traceId, "string");
  assert.match(envelope.traceId, /^trc_/);
  assert.equal(typeof envelope.timestamp, "string");
  assert.notEqual(Number.isNaN(Date.parse(envelope.timestamp)), true);
}

test("canonical CLI writes JSON error envelope to stderr", () => {
  const result = runCanonicalCli([]);
  assert.equal(result.status, 1);
  assert.equal(result.stdout, "");

  const envelope = parseSingleJsonLine(result.stderr, "stderr");
  assertCommonEnvelopeFields(envelope, false, "unknown");
  assert.equal(typeof envelope.error, "object");
  assert.equal(typeof envelope.error.category, "string");
  assert.equal(typeof envelope.error.message, "string");
  assert.equal(typeof envelope.error.retryable, "boolean");
});

test("canonical CLI writes JSON success envelope to stdout", () => {
  const result = runCanonicalCli([
    "draft",
    "--text",
    "allow transfers up to 1 ether to 0x1111111111111111111111111111111111111111",
  ]);
  assert.equal(result.status, 0);
  assert.equal(result.stderr, "");

  const envelope = parseSingleJsonLine(result.stdout, "stdout");
  assertCommonEnvelopeFields(envelope, true, "policy.draft");
  assert.equal(typeof envelope.result, "object");
});

test("unknown command failures preserve the attempted command id", () => {
  const result = runCanonicalCli(["not-a-real-command"]);
  assert.equal(result.status, 1);

  const envelope = parseSingleJsonLine(result.stderr, "stderr");
  assertCommonEnvelopeFields(envelope, false, "not-a-real-command");
});
