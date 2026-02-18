import test from "node:test";
import assert from "node:assert/strict";
import { runCliWithRuntime } from "../dist/src/agent-wallet-cli.js";

const BASE_RUNTIME = Object.freeze({
  canisterId: "ryjl3-tyaaa-aaaaa-aaaba-cai",
  host: "https://icp-api.io",
  identityPath: "./agent-identity.json",
  timeoutMs: 300_000,
  pollIntervalMs: 2_000,
});

function createWalletStub(calls) {
  return {
    async fetchWithPayment(url, init, options) {
      calls.push({ url, init, options });
      return {
        status: 200,
        headers: new Headers({ "content-type": "application/json" }),
        async text() {
          return "{\"ok\":true}";
        },
      };
    },
    _debugCanisterClient() {
      return {};
    },
  };
}

function createSdkStub(calls) {
  return {
    AgentWallet: {
      async create() {
        return createWalletStub(calls);
      },
    },
  };
}

test("x402 pay requires url positional", async () => {
  await assert.rejects(
    () =>
      runCliWithRuntime(["x402", "pay", "--dedup-key", "dedup-1"], BASE_RUNTIME, {
        loadSdk: async () => createSdkStub([]),
      }),
    /x402 pay requires <url>/i,
  );
});

test("x402 pay requires dedup key", async () => {
  await assert.rejects(
    () =>
      runCliWithRuntime(["x402", "pay", "https://api.example/resource"], BASE_RUNTIME, {
        loadSdk: async () => createSdkStub([]),
      }),
    /x402 pay requires --dedup-key/i,
  );
});

test("x402 pay supports short-form grammar and maps to fetchWithPayment call", async () => {
  const calls = [];
  const result = await runCliWithRuntime(
    [
      "x402",
      "pay",
      "https://api.example/resource",
      "-X",
      "POST",
      "-d",
      "{\"amount\":\"1\"}",
      "-q",
      "foo=bar&trace=1",
      "-h",
      "{\"Content-Type\":\"application/json\",\"X-Agent\":\"wallet-cli\"}",
      "--dedup-key",
      "dedup-1",
      "--max-amount",
      "100",
      "--wait-for-approval",
      "--approval-timeout-ms",
      "1234",
    ],
    BASE_RUNTIME,
    {
      loadSdk: async () => createSdkStub(calls),
    },
  );

  assert.equal(result.command, "x402.pay");
  assert.deepEqual(result.result, {
    status: 200,
    headers: {
      "content-type": "application/json",
    },
    body: "{\"ok\":true}",
  });

  assert.equal(calls.length, 1);
  assert.equal(calls[0].url, "https://api.example/resource?foo=bar&trace=1");
  assert.deepEqual(calls[0].init, {
    method: "POST",
    body: "{\"amount\":\"1\"}",
    headers: {
      "Content-Type": "application/json",
      "X-Agent": "wallet-cli",
    },
  });
  assert.equal(calls[0].options.dedupKey, "dedup-1");
  assert.equal(calls[0].options.maxAmount, "100");
  assert.equal(calls[0].options.waitForApproval, true);
  assert.equal(calls[0].options.approvalTimeoutMs, 1234);
});
