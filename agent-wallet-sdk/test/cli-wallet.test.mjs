import test from "node:test";
import assert from "node:assert/strict";
import { runCliWithRuntime } from "../dist/src/agent-wallet-cli.js";

const BASE_RUNTIME = Object.freeze({
  canisterId: "ryjl3-tyaaa-aaaaa-aaaba-cai",
  host: "https://icp-api.io",
  identityPath: "./agent-identity.json",
  rpcUrl: "https://rpc.example",
  timeoutMs: 300_000,
  pollIntervalMs: 2_000,
});

function createWalletStub(info) {
  return {
    async getWalletInfo() {
      return info;
    },
    async getWalletBalance(input) {
      const rpcHeaders = new Headers(input.rpcHeaders ?? {});
      rpcHeaders.set("Content-Type", "application/json");
      const walletInfo = await this.getWalletInfo();

      const call = async (method, params) => {
        const response = await globalThis.fetch("https://rpc.example", {
          method: "POST",
          headers: rpcHeaders,
          body: JSON.stringify({
            jsonrpc: "2.0",
            id: 1,
            method,
            params,
          }),
        });
        if (!response.ok) {
          throw new Error(`RPC HTTP ${response.status}: ${await response.text()}`);
        }

        const payload = await response.json();
        if (payload.error) {
          throw new Error(`RPC error (${payload.error.code ?? "unknown"}): ${payload.error.message}`);
        }

        if (typeof payload.result !== "string") {
          throw new Error(`RPC returned non-string ${method === "eth_getBalance" ? "native balance" : "token balance"}: ${typeof payload.result}`);
        }

        return payload.result;
      };

      const blockTag = input.blockTag ?? "latest";
      const nativeBalance = await call("eth_getBalance", [walletInfo.evmAddress, blockTag]);
      const tokenBalances = [];
      for (const token of input.tokens) {
        try {
          const tokenBalance = await call("eth_call", [
            { to: token, data: `0x70a08231${walletInfo.evmAddress.slice(2).padStart(64, "0")}` },
            blockTag,
          ]);
          tokenBalances.push({ token, ok: true, balance: tokenBalance });
        } catch (error) {
          tokenBalances.push({
            token,
            ok: false,
            reasonCode: "token_balance_read_failed",
            message: error.message,
          });
        }
      }

      const tokenFailures = tokenBalances.filter((entry) => entry.ok === false);
      if (input.strict && tokenFailures.length > 0) {
        const error = new Error(`Token balance read failed for ${tokenFailures.length} token(s)`);
        error.reasonCode = "token_balance_read_failed";
        throw error;
      }

      return {
        walletId: walletInfo.walletId,
        evmAddress: walletInfo.evmAddress,
        chainId: input.chainId,
        blockTag,
        nativeBalance,
        tokenBalances,
      };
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

function createJsonRpcResponse(payload, status = 200) {
  return {
    ok: status >= 200 && status < 300,
    status,
    async json() {
      return payload;
    },
    async text() {
      return JSON.stringify(payload);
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

test("wallet balance returns native and token balances with itemized token failures", async () => {
  const info = {
    principal: "w7x7r-cok77-xa",
    walletId: "wal-123",
    evmAddress: "0x1111111111111111111111111111111111111111",
  };
  const tokenOk = "0x2222222222222222222222222222222222222222";
  const tokenFail = "0x3333333333333333333333333333333333333333";
  const calls = [];
  const originalFetch = globalThis.fetch;

  try {
    globalThis.fetch = async (_url, init) => {
      const payload = JSON.parse(init.body);
      calls.push(payload);

      if (payload.method === "eth_getBalance") {
        return createJsonRpcResponse({ jsonrpc: "2.0", id: payload.id, result: "0x64" });
      }

      if (payload.method === "eth_call" && payload.params[0]?.to?.toLowerCase() === tokenOk) {
        return createJsonRpcResponse({ jsonrpc: "2.0", id: payload.id, result: "0x05" });
      }

      return createJsonRpcResponse({
        jsonrpc: "2.0",
        id: payload.id,
        error: {
          code: 3,
          message: "execution reverted",
        },
      });
    };

    const result = await runCliWithRuntime(
      [
        "wallet",
        "balance",
        "--chain-id",
        "8453",
        "--token",
        tokenOk,
        "--token",
        tokenFail,
        "--block",
        "safe",
      ],
      BASE_RUNTIME,
      {
        loadSdk: async () => createSdkStub(info),
      },
    );

    assert.equal(result.command, "wallet.balance");
    assert.deepEqual(result.result, {
      walletId: info.walletId,
      evmAddress: info.evmAddress,
      chainId: 8453,
      blockTag: "safe",
      nativeBalance: "0x64",
      tokenBalances: [
        {
          token: tokenOk,
          ok: true,
          balance: "0x05",
        },
        {
          token: tokenFail,
          ok: false,
          reasonCode: "token_balance_read_failed",
          message: "RPC error (3): execution reverted",
        },
      ],
    });

    assert.equal(calls[0].method, "eth_getBalance");
    assert.equal(calls[1].method, "eth_call");
    assert.equal(calls[2].method, "eth_call");
  } finally {
    globalThis.fetch = originalFetch;
  }
});

test("wallet balance strict mode fails closed when any token read fails", async () => {
  const info = {
    principal: "w7x7r-cok77-xa",
    walletId: "wal-123",
    evmAddress: "0x1111111111111111111111111111111111111111",
  };
  const tokenFail = "0x3333333333333333333333333333333333333333";
  const originalFetch = globalThis.fetch;

  try {
    globalThis.fetch = async (_url, init) => {
      const payload = JSON.parse(init.body);
      if (payload.method === "eth_getBalance") {
        return createJsonRpcResponse({ jsonrpc: "2.0", id: payload.id, result: "0x64" });
      }

      return createJsonRpcResponse({
        jsonrpc: "2.0",
        id: payload.id,
        error: {
          code: 3,
          message: "execution reverted",
        },
      });
    };

    await assert.rejects(
      () =>
        runCliWithRuntime(
          [
            "wallet",
            "balance",
            "--chain-id",
            "8453",
            "--token",
            tokenFail,
            "--strict",
          ],
          BASE_RUNTIME,
          {
            loadSdk: async () => createSdkStub(info),
          },
        ),
      (error) => {
        assert.equal(error.reasonCode, "token_balance_read_failed");
        assert.match(error.message, /token balance read failed/i);
        return true;
      },
    );
  } finally {
    globalThis.fetch = originalFetch;
  }
});

test("wallet balance fails when rpc url is missing for chain", async () => {
  const info = {
    principal: "w7x7r-cok77-xa",
    walletId: "wal-123",
    evmAddress: "0x1111111111111111111111111111111111111111",
  };

  await assert.rejects(
    () =>
      runCliWithRuntime(["wallet", "balance", "--chain-id", "8453"], {
        ...BASE_RUNTIME,
        rpcUrl: undefined,
      }, {
        loadSdk: async () => createSdkStub(info),
      }),
    (error) => {
      assert.equal(error.reasonCode, "rpc_missing_for_chain");
      return true;
    },
  );
});

test("wallet balance normalizes token addresses before eth_call", async () => {
  const info = {
    principal: "w7x7r-cok77-xa",
    walletId: "wal-123",
    evmAddress: "0x1111111111111111111111111111111111111111",
  };
  const token = "0xABCDEFABCDEFABCDEFABCDEFABCDEFABCDEFABCD";
  const normalizedToken = token.toLowerCase();
  const calls = [];
  const originalFetch = globalThis.fetch;

  try {
    globalThis.fetch = async (_url, init) => {
      const payload = JSON.parse(init.body);
      calls.push(payload);

      if (payload.method === "eth_getBalance") {
        return {
          ok: true,
          status: 200,
          json: async () => ({ jsonrpc: "2.0", id: payload.id, result: "0x64" }),
          text: async () => "",
        };
      }

      return {
        ok: true,
        status: 200,
        json: async () => ({ jsonrpc: "2.0", id: payload.id, result: "0x05" }),
        text: async () => "",
      };
    };

    const result = await runCliWithRuntime(
      ["wallet", "balance", "--chain-id", "8453", "--token", token],
      BASE_RUNTIME,
      {
        loadSdk: async () => ({ AgentWallet: { create: async () => createWalletStub(info) } }),
      },
    );

    assert.equal(result.command, "wallet.balance");
    assert.equal(calls[1].params[0].to, normalizedToken);
  } finally {
    globalThis.fetch = originalFetch;
  }
});

test("wallet balance defaults block tag to latest", async () => {
  const info = {
    principal: "w7x7r-cok77-xa",
    walletId: "wal-123",
    evmAddress: "0x1111111111111111111111111111111111111111",
  };
  const calls = [];
  const originalFetch = globalThis.fetch;

  try {
    globalThis.fetch = async (_url, init) => {
      const payload = JSON.parse(init.body);
      calls.push(payload);
      return {
        ok: true,
        status: 200,
        json: async () => ({ jsonrpc: "2.0", id: payload.id, result: "0x64" }),
        text: async () => "",
      };
    };

    const result = await runCliWithRuntime(
      ["wallet", "balance", "--chain-id", "8453"],
      BASE_RUNTIME,
      {
        loadSdk: async () => ({ AgentWallet: { create: async () => createWalletStub(info) } }),
      },
    );

    assert.equal(result.command, "wallet.balance");
    assert.deepEqual(result.result.tokenBalances, []);
    assert.equal(calls[0].params[1], "latest");
  } finally {
    globalThis.fetch = originalFetch;
  }
});
