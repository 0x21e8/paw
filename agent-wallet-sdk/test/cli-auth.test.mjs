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

function createCanisterError(reasonCode, message = "canister error") {
  const error = new Error(message);
  error.reasonCode = reasonCode;
  return error;
}

function createMockWallet(info) {
  return {
    async getWalletInfo() {
      return info;
    },
    _debugCanisterClient() {
      return {};
    },
  };
}

function createSdkStub(sequence, parseInviteUrl) {
  const createCalls = [];
  let cursor = 0;

  return {
    createCalls,
    sdk: {
      AgentWallet: {
        async create(config) {
          createCalls.push(config);
          const current = sequence[cursor];
          cursor += 1;

          if (!current) {
            throw new Error("AgentWallet.create called more times than expected");
          }
          if (current.type === "throw") {
            throw current.error;
          }

          return current.wallet;
        },
      },
      parseInviteUrl:
        parseInviteUrl ??
        ((inviteUrl) => {
          assert.match(inviteUrl, /^agentwallet:\/\//);
          return {
            inviteId: "inv-1",
            inviteSecret: "secret-1",
            canisterId: "ryjl3-tyaaa-aaaaa-aaaba-cai",
          };
        }),
    },
  };
}

test("auth claim requires --invite", async () => {
  await assert.rejects(
    () =>
      runCliWithRuntime(["auth", "claim"], BASE_RUNTIME, {
        loadSdk: async () => ({
          AgentWallet: { create: async () => createMockWallet({}) },
          parseInviteUrl: () => ({}),
        }),
      }),
    /auth claim requires --invite/i,
  );
});

test("auth claim claims invite when wallet was unresolved", async () => {
  const walletInfo = {
    principal: "w7x7r-cok77-xa",
    walletId: "wal-1",
    evmAddress: "0x1111111111111111111111111111111111111111",
  };
  const unresolved = createCanisterError("wallet_not_found", "No wallet associated with this principal");
  const stub = createSdkStub([
    { type: "throw", error: unresolved },
    { type: "return", wallet: createMockWallet(walletInfo) },
  ]);

  const result = await runCliWithRuntime(
    [
      "auth",
      "claim",
      "--invite",
      "agentwallet://invite?canister_id=ryjl3-tyaaa-aaaaa-aaaba-cai&invite_id=inv-1&invite_secret=secret-1",
    ],
    BASE_RUNTIME,
    {
      loadSdk: async () => stub.sdk,
    },
  );

  assert.equal(result.command, "auth.claim");
  assert.deepEqual(result.result, {
    principal: walletInfo.principal,
    walletId: walletInfo.walletId,
    evmAddress: walletInfo.evmAddress,
    canisterId: BASE_RUNTIME.canisterId,
    host: BASE_RUNTIME.host,
    onboarding: {
      claimedInvite: true,
      inviteId: "inv-1",
    },
  });
  assert.equal(stub.createCalls.length, 2);
  assert.equal(stub.createCalls[0].inviteUrl, undefined);
  assert.equal(
    stub.createCalls[1].inviteUrl,
    "agentwallet://invite?canister_id=ryjl3-tyaaa-aaaaa-aaaba-cai&invite_id=inv-1&invite_secret=secret-1",
  );
});

test("auth claim handles already-claimed invite deterministically", async () => {
  const walletInfo = {
    principal: "w7x7r-cok77-xa",
    walletId: "wal-1",
    evmAddress: "0x1111111111111111111111111111111111111111",
  };
  const unresolved = createCanisterError("wallet_not_found");
  const alreadyClaimed = createCanisterError("invite_already_claimed", "invite was already claimed");
  const stub = createSdkStub([
    { type: "throw", error: unresolved },
    { type: "throw", error: alreadyClaimed },
    { type: "return", wallet: createMockWallet(walletInfo) },
  ]);

  const result = await runCliWithRuntime(
    [
      "auth",
      "claim",
      "--invite",
      "agentwallet://invite?canister_id=ryjl3-tyaaa-aaaaa-aaaba-cai&invite_id=inv-1&invite_secret=secret-1",
    ],
    BASE_RUNTIME,
    {
      loadSdk: async () => stub.sdk,
    },
  );

  assert.equal(result.command, "auth.claim");
  assert.equal(result.result.onboarding.claimedInvite, false);
  assert.equal(result.result.onboarding.inviteId, "inv-1");
});

test("auth status returns unresolved snapshot for onboarding gaps", async () => {
  const unresolved = createCanisterError("wallet_not_found", "No wallet associated with this principal");
  const stub = createSdkStub([{ type: "throw", error: unresolved }]);

  const result = await runCliWithRuntime(["auth", "status"], BASE_RUNTIME, {
    loadSdk: async () => stub.sdk,
  });

  assert.equal(result.command, "auth.status");
  assert.deepEqual(result.result, {
    onboarded: false,
    canisterId: BASE_RUNTIME.canisterId,
    host: BASE_RUNTIME.host,
    walletResolution: {
      status: "Unresolved",
      reasonCode: "wallet_not_found",
      message: "No wallet associated with this principal",
    },
  });
});

test("auth status returns wallet snapshot when onboarded", async () => {
  const walletInfo = {
    principal: "w7x7r-cok77-xa",
    walletId: "wal-1",
    evmAddress: "0x1111111111111111111111111111111111111111",
  };
  const stub = createSdkStub([{ type: "return", wallet: createMockWallet(walletInfo) }]);

  const result = await runCliWithRuntime(["auth", "status"], BASE_RUNTIME, {
    loadSdk: async () => stub.sdk,
  });

  assert.equal(result.command, "auth.status");
  assert.deepEqual(result.result, {
    onboarded: true,
    principal: walletInfo.principal,
    walletId: walletInfo.walletId,
    evmAddress: walletInfo.evmAddress,
    canisterId: BASE_RUNTIME.canisterId,
    host: BASE_RUNTIME.host,
    walletResolution: {
      status: "Resolved",
    },
  });
});
