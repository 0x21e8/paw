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

function createWalletStub(info) {
  return {
    async getWalletInfo() {
      return info;
    },
    _debugCanisterClient() {
      return {};
    },
  };
}

function createSdkStub(info) {
  return {
    AgentWallet: {
      async create() {
        return createWalletStub(info);
      },
    },
  };
}

test("wallet show returns canonical wallet snapshot", async () => {
  const info = {
    principal: "w7x7r-cok77-xa",
    walletId: "wal-123",
    evmAddress: "0x1111111111111111111111111111111111111111",
  };
  const result = await runCliWithRuntime(
    ["wallet", "show", "--chain-id", "8453"],
    BASE_RUNTIME,
    {
      loadSdk: async () => createSdkStub(info),
    },
  );

  assert.equal(result.command, "wallet.show");
  assert.deepEqual(result.result, {
    walletId: info.walletId,
    evmAddress: info.evmAddress,
    chainId: 8453,
  });
});

test("wallet show requires --chain-id", async () => {
  await assert.rejects(
    () =>
      runCliWithRuntime(["wallet", "show"], BASE_RUNTIME, {
        loadSdk: async () => createSdkStub({
          principal: "w7x7r-cok77-xa",
          walletId: "wal-123",
          evmAddress: "0x1111111111111111111111111111111111111111",
        }),
      }),
    /wallet show requires --chain-id/i,
  );
});

test("wallet show rejects mismatched --wallet-id", async () => {
  const info = {
    principal: "w7x7r-cok77-xa",
    walletId: "wal-123",
    evmAddress: "0x1111111111111111111111111111111111111111",
  };

  await assert.rejects(
    () =>
      runCliWithRuntime(
        ["wallet", "show", "--chain-id", "8453", "--wallet-id", "wal-other"],
        BASE_RUNTIME,
        {
          loadSdk: async () => createSdkStub(info),
        },
      ),
    /wallet show resolved wallet id does not match --wallet-id/i,
  );
});
