import test from "node:test";
import assert from "node:assert/strict";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import {
  CLI_EXIT_CODES,
  parseGlobalCliFlags,
  resolveGlobalRuntimeConfig,
} from "../dist/src/agent-wallet-cli.js";

const testDir = path.dirname(fileURLToPath(import.meta.url));
const sdkRoot = path.resolve(testDir, "..");
const canonicalCliPath = path.join(sdkRoot, "dist/src/agent-wallet-cli.js");

function runCanonicalCli(args = [], env = process.env) {
  return spawnSync(process.execPath, [canonicalCliPath, ...args], {
    cwd: sdkRoot,
    encoding: "utf8",
    env,
  });
}

test("parseGlobalCliFlags extracts global options before command", () => {
  const parsed = parseGlobalCliFlags([
    "--profile",
    "local",
    "--trace-id",
    "trc_manual",
    "transfer",
    "--to",
    "0x1111111111111111111111111111111111111111",
    "--dedup-key",
    "command-local",
  ]);

  assert.deepEqual(parsed.globalFlags, {
    profile: "local",
    traceId: "trc_manual",
  });
  assert.deepEqual(parsed.commandArgv, [
    "transfer",
    "--to",
    "0x1111111111111111111111111111111111111111",
    "--dedup-key",
    "command-local",
  ]);
});

test("parseGlobalCliFlags rejects unknown global options before command", () => {
  assert.throws(
    () => parseGlobalCliFlags(["--unknown-global", "draft", "--text", "x"]),
    /unknown global option/i,
  );
});

test("resolveGlobalRuntimeConfig enforces flags over env/profile/sidecar/defaults", () => {
  const resolved = resolveGlobalRuntimeConfig({
    globalFlags: {
      profile: "local",
      traceId: "trc_flag",
      dedupKey: "dedup_flag",
      timeoutMs: "111",
      pollIntervalMs: "11",
      canisterId: "flag-canister",
      host: "https://flag.host",
      identityPath: "/tmp/flag-identity.json",
      rpcUrl: "https://flag.rpc",
    },
    env: {
      AGENT_WALLET_PROFILE: "ic",
      AGENT_WALLET_TRACE_ID: "trc_env",
      AGENT_WALLET_DEDUP_KEY: "dedup_env",
      AGENT_WALLET_TIMEOUT_MS: "222",
      AGENT_WALLET_POLL_INTERVAL_MS: "22",
      AGENT_WALLET_CANISTER_ID: "env-canister",
      ICP_HOST: "https://env.host",
      AGENT_WALLET_IDENTITY_PATH: "/tmp/env-identity.json",
      AGENT_WALLET_RPC_URL: "https://env.rpc",
    },
    profileConfig: {
      traceId: "trc_profile",
      dedupKey: "dedup_profile",
      timeoutMs: 333,
      pollIntervalMs: 33,
      canisterId: "profile-canister",
      host: "https://profile.host",
      identityPath: "/tmp/profile-identity.json",
      rpcUrl: "https://profile.rpc",
    },
    sidecarConfig: {
      canisterId: "sidecar-canister",
      host: "https://sidecar.host",
      version: 1,
      updatedAtNs: 1n,
    },
  });

  assert.equal(resolved.profile, "local");
  assert.equal(resolved.traceId, "trc_flag");
  assert.equal(resolved.dedupKey, "dedup_flag");
  assert.equal(resolved.timeoutMs, 111);
  assert.equal(resolved.pollIntervalMs, 11);
  assert.equal(resolved.canisterId, "flag-canister");
  assert.equal(resolved.host, "https://flag.host");
  assert.equal(resolved.identityPath, "/tmp/flag-identity.json");
  assert.equal(resolved.rpcUrl, "https://flag.rpc");
});

test("resolveGlobalRuntimeConfig falls back env -> profile -> sidecar -> defaults", () => {
  const resolved = resolveGlobalRuntimeConfig({
    globalFlags: {},
    env: {
      AGENT_WALLET_TIMEOUT_MS: "222",
      AGENT_WALLET_POLL_INTERVAL_MS: "22",
    },
    profileConfig: {
      canisterId: "profile-canister",
      host: "https://profile.host",
      identityPath: "/tmp/profile-identity.json",
      dedupKey: "dedup_profile",
      rpcUrl: "https://profile.rpc",
    },
    sidecarConfig: {
      canisterId: "sidecar-canister",
      host: "https://sidecar.host",
      version: 1,
      updatedAtNs: 1n,
    },
  });

  assert.equal(resolved.timeoutMs, 222);
  assert.equal(resolved.pollIntervalMs, 22);
  assert.equal(resolved.canisterId, "profile-canister");
  assert.equal(resolved.host, "https://profile.host");
  assert.equal(resolved.identityPath, "/tmp/profile-identity.json");
  assert.equal(resolved.dedupKey, "dedup_profile");
  assert.equal(resolved.rpcUrl, "https://profile.rpc");
});

test("resolveGlobalRuntimeConfig uses sidecar and defaults when higher layers are missing", () => {
  const resolved = resolveGlobalRuntimeConfig({
    globalFlags: {},
    env: {},
    profileConfig: {},
    sidecarConfig: {
      canisterId: "sidecar-canister",
      host: "https://sidecar.host",
      version: 1,
      updatedAtNs: 1n,
    },
  });

  assert.equal(resolved.profile, "ic");
  assert.equal(resolved.canisterId, "sidecar-canister");
  assert.equal(resolved.host, "https://sidecar.host");
  assert.equal(resolved.identityPath, "./agent-identity.json");
  assert.equal(resolved.timeoutMs, 300000);
  assert.equal(resolved.pollIntervalMs, 2000);
  assert.equal(resolved.traceId, undefined);
});

test("resolveGlobalRuntimeConfig parses x402 facilitator allowlist from environment", () => {
  const resolved = resolveGlobalRuntimeConfig({
    globalFlags: {},
    env: {
      AGENT_WALLET_X402_FACILITATOR_ALLOWLIST: "https://facilitator.example, https://another.example/",
    AGENT_WALLET_TIMEOUT_MS: "300000",
      AGENT_WALLET_POLL_INTERVAL_MS: "2000",
    },
    profileConfig: {
      x402FacilitatorAllowlist: "https://profile.example",
    },
    sidecarConfig: {},
  });

  assert.deepEqual(resolved.x402FacilitatorAllowlist, [
    "https://facilitator.example",
    "https://another.example/"
  ]);
});

test("resolveGlobalRuntimeConfig parses profile x402 facilitator allowlist when env is absent", () => {
  const resolved = resolveGlobalRuntimeConfig({
    globalFlags: {},
    env: {},
    profileConfig: {
      x402FacilitatorAllowlist: ["https://profile-a.example", "https://profile-b.example"],
      timeoutMs: 300_000,
      pollIntervalMs: 2_000,
    },
    sidecarConfig: {},
  });

  assert.deepEqual(resolved.x402FacilitatorAllowlist, [
    "https://profile-a.example",
    "https://profile-b.example",
  ]);
});

test("trace id can be set via global flag", () => {
  const result = runCanonicalCli([
    "--trace-id",
    "trc_fixed",
    "draft",
    "--text",
    "allow transfers up to 1 ether to 0x1111111111111111111111111111111111111111",
  ]);

  assert.equal(result.status, CLI_EXIT_CODES.success);
  const envelope = JSON.parse(result.stdout.trim());
  assert.equal(envelope.traceId, "trc_fixed");
});
