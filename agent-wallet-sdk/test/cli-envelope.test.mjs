import test from "node:test";
import assert from "node:assert/strict";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import {
  CLI_EXIT_CODES,
  mapReasonCodeToExitCode,
  resolveFailureExitCode,
} from "../dist/src/agent-wallet-cli.js";

const testDir = path.dirname(fileURLToPath(import.meta.url));
const sdkRoot = path.resolve(testDir, "..");
const canonicalCliPath = path.join(sdkRoot, "dist/src/agent-wallet-cli.js");

function runCanonicalCli(args = [], extraEnv = {}) {
  return spawnSync(process.execPath, [canonicalCliPath, ...args], {
    cwd: sdkRoot,
    encoding: "utf8",
    env: {
      ...process.env,
      ...extraEnv,
    },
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
  assert.equal(result.status, CLI_EXIT_CODES.usageValidation);
  assert.equal(result.stdout, "");

  const envelope = parseSingleJsonLine(result.stderr, "stderr");
  assertCommonEnvelopeFields(envelope, false, "unknown");
  assert.equal(typeof envelope.error, "object");
  assert.equal(typeof envelope.error.category, "string");
  assert.equal(typeof envelope.error.message, "string");
  assert.equal(typeof envelope.error.retryable, "boolean");
});

test("agent-facing CLI rejects removed policy commands", () => {
  const legacyCommands = [
    { args: ["draft"], expectedCommand: "draft", expectedMessage: /Unknown command: draft/i },
    {
      args: ["policy", "activate"],
      expectedCommand: "policy",
      expectedMessage: /Unknown command: policy/i,
    },
    {
      args: ["policy", "bind"],
      expectedCommand: "policy",
      expectedMessage: /Unknown command: policy/i,
    },
    {
      args: ["approval"],
      expectedCommand: "approval",
      expectedMessage: /Unknown command: approval/i,
    },
    {
      args: ["approval", "decide"],
      expectedCommand: "approval",
      expectedMessage: /Unknown command: approval/i,
    },
  ];

  for (const command of legacyCommands) {
    const result = runCanonicalCli(command.args);
    assert.equal(result.status, CLI_EXIT_CODES.usageValidation);
    assert.equal(result.stdout, "");

    const envelope = parseSingleJsonLine(result.stderr, "stderr");
    assertCommonEnvelopeFields(envelope, false, command.expectedCommand);
    assert.equal(typeof envelope.error, "object");
    assert.match(envelope.error.message, command.expectedMessage);
  }
});

test("unknown command failures preserve the attempted command id", () => {
  const result = runCanonicalCli(["not-a-real-command"]);
  assert.equal(result.status, CLI_EXIT_CODES.usageValidation);

  const envelope = parseSingleJsonLine(result.stderr, "stderr");
  assertCommonEnvelopeFields(envelope, false, "not-a-real-command");
});

test("auth claim validation failures preserve auth.claim command id", () => {
  const result = runCanonicalCli(["auth", "claim"]);
  assert.equal(result.status, CLI_EXIT_CODES.usageValidation);

  const envelope = parseSingleJsonLine(result.stderr, "stderr");
  assertCommonEnvelopeFields(envelope, false, "auth.claim");
  assert.match(envelope.error.message, /auth claim requires --invite/i);
});

test("wallet show validation failures preserve wallet.show command id", () => {
  const result = runCanonicalCli(["wallet", "show"]);
  assert.equal(result.status, CLI_EXIT_CODES.usageValidation);

  const envelope = parseSingleJsonLine(result.stderr, "stderr");
  assertCommonEnvelopeFields(envelope, false, "wallet.show");
  assert.match(envelope.error.message, /wallet show requires --chain-id/i);
});

test("wallet balance validation failures preserve wallet.balance command id", () => {
  const result = runCanonicalCli(["wallet", "balance"]);
  assert.equal(result.status, CLI_EXIT_CODES.usageValidation);

  const envelope = parseSingleJsonLine(result.stderr, "stderr");
  assertCommonEnvelopeFields(envelope, false, "wallet.balance");
  assert.match(envelope.error.message, /wallet balance requires --chain-id/i);
});

test("send validation failures preserve send command id", () => {
  const result = runCanonicalCli(["send"], {
    AGENT_WALLET_CANISTER_ID: "aaaaa-aa",
  });
  assert.equal(result.status, CLI_EXIT_CODES.usageValidation);

  const envelope = parseSingleJsonLine(result.stderr, "stderr");
  assertCommonEnvelopeFields(envelope, false, "send");
  assert.match(envelope.error.message, /send requires --chain-id, --to, --amount, and --explanation/i);
});

test("x402 pay validation failures preserve x402.pay command id", () => {
  const result = runCanonicalCli(["x402", "pay"]);
  assert.equal(result.status, CLI_EXIT_CODES.usageValidation);

  const envelope = parseSingleJsonLine(result.stderr, "stderr");
  assertCommonEnvelopeFields(envelope, false, "x402.pay");
  assert.match(envelope.error.message, /x402 pay requires <url>/i);
});

test("reason code mapping to exit codes is deterministic", () => {
  const cases = [
    ["policy_default_deny", CLI_EXIT_CODES.policyDenied],
    ["default_deny", CLI_EXIT_CODES.policyDenied],
    ["preflight_invalid_to", CLI_EXIT_CODES.executionInvalid],
    ["execution_invalid_nonce", CLI_EXIT_CODES.executionInvalid],
    ["token_balance_read_failed", CLI_EXIT_CODES.executionInvalid],
    ["duplicate_dedup_key", CLI_EXIT_CODES.replayConflict],
    ["x402_nonce_replay", CLI_EXIT_CODES.replayConflict],
    ["x402_invalid_version", CLI_EXIT_CODES.x402Failure],
    ["x402_timeout_exceeded", CLI_EXIT_CODES.deadlineExceeded],
    ["unauthorized_callback_caller", CLI_EXIT_CODES.callbackViolation],
    ["invalid_transition::created_approved", CLI_EXIT_CODES.callbackViolation],
    ["invite_not_found", CLI_EXIT_CODES.authIdentityOnboarding],
    ["agent_not_active", CLI_EXIT_CODES.authIdentityOnboarding],
    ["rpc_missing_for_chain", CLI_EXIT_CODES.configBootstrap],
  ];

  for (const [reasonCode, expected] of cases) {
    assert.equal(mapReasonCodeToExitCode(reasonCode), expected, reasonCode);
  }
});

test("failure resolution falls back deterministically when reason code is missing", () => {
  assert.equal(
    resolveFailureExitCode(new Error("Timed out waiting for request approval: req-1"), {}),
    CLI_EXIT_CODES.approvalTimeout,
  );
  assert.equal(
    resolveFailureExitCode(new Error("RPC HTTP 503: upstream unavailable"), {
      error: { category: "transport" },
    }),
    CLI_EXIT_CODES.upstreamTransport,
  );
  assert.equal(
    resolveFailureExitCode(new Error("unexpected"), { error: { category: "internal" } }),
    CLI_EXIT_CODES.internalUnexpected,
  );
});
