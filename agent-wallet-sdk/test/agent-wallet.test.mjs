import test from "node:test";
import assert from "node:assert/strict";

import { AgentWallet } from "../dist/src/index.js";

function makeWallet(input = {}) {
  return new AgentWallet({
    canisterClient: input.canisterClient ?? {},
    paymentEngine: input.paymentEngine ?? {},
    evmActions: input.evmActions ?? {},
    walletInfo: input.walletInfo ?? {
      principal: "aaaaa-aa",
      walletId: "wallet-1",
      evmAddress: "0x1111111111111111111111111111111111111111"
    }
  });
}

function policyExplainFixture() {
  return {
    decision: "AutoApprove",
    evaluatedPolicies: [],
    matchedRules: [],
    failedConditions: [],
    reasonCode: "AUTO",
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

test("send delegates to EVM action transfer adapter", async () => {
  const calls = [];
  const expected = {
    requestId: "req-send-1",
    status: "Approved",
    policyDecision: "AutoApprove",
    policyExplain: policyExplainFixture(),
  };
  const wallet = makeWallet({
    evmActions: {
      async transfer(input) {
        calls.push(input);
        return expected;
      },
    },
  });

  const input = {
    chainId: 8453,
    to: "0x1111111111111111111111111111111111111111",
    amount: "1.23",
    explanation: "pay",
    dedupKey: "dedup-1",
  };
  const result = await wallet.send(input);

  assert.deepEqual(calls, [input]);
  assert.deepEqual(result, expected);
});

test("waitForApproval throws when request is still pending", async () => {
  const wallet = makeWallet({
    canisterClient: {
      async pollForApproval() {
        return "PendingApproval";
      },
    },
  });

  await assert.rejects(
    () => wallet.waitForApproval("req-2"),
    (error) => /Request is still pending approval/.test(error.message),
  );
});

test("waitForApproval returns non-pending status", async () => {
  const wallet = makeWallet({
    canisterClient: {
      async pollForApproval() {
        return "Approved";
      },
    },
  });

  const status = await wallet.waitForApproval("req-3");
  assert.equal(status, "Approved");
});

test("refreshWalletInfo updates cached wallet info", async () => {
  const wallet = makeWallet({
    canisterClient: {
      async getWalletInfo() {
        return {
          principal: "bbbbb-aa",
          walletId: "wallet-2",
          evmAddress: "0x2222222222222222222222222222222222222222",
        };
      },
    },
  });

  const before = await wallet.getWalletInfo();
  const after = await wallet.refreshWalletInfo();

  assert.equal(before.walletId, "wallet-1");
  assert.equal(after.walletId, "wallet-2");
});

test("executeRequest signs, broadcasts raw tx, and reports hash callback", async () => {
  const calls = {
    poll: [],
    sign: [],
    callback: [],
    provider: []
  };
  const expectedHash = "0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
  const wallet = makeWallet({
    canisterClient: {
      async pollForApproval(requestId, opts) {
        calls.poll.push({ requestId, opts });
        return "Approved";
      },
      async buildSignedEvmTransaction(input) {
        calls.sign.push(input);
        return {
          requestId: input.requestId,
          status: "Processing",
          signedTx: {
            rawTxHex: "0x02beef",
            txHash: expectedHash,
            from: "0x1111111111111111111111111111111111111111",
            chainId: 8453,
            nonce: input.nonce,
            gasLimit: input.gasLimit,
            maxFeePerGas: input.maxFeePerGas,
            maxPriorityFeePerGas: input.maxPriorityFeePerGas
          }
        };
      },
      async submitTxHashCallback(requestId, txHash) {
        calls.callback.push({ requestId, txHash });
        return "Processing";
      }
    }
  });

  const provider = {
    async request(input) {
      calls.provider.push(input);
      return expectedHash;
    }
  };

  const result = await wallet.executeRequest(
    "req-1",
    provider,
    {
      nonce: "9",
      gasLimit: "21000",
      maxFeePerGas: "1000000000",
      maxPriorityFeePerGas: "100000000"
    },
    {
      waitForApproval: { timeoutMs: 50, intervalMs: 10 }
    }
  );

  assert.equal(calls.poll.length, 1);
  assert.deepEqual(calls.poll[0], {
    requestId: "req-1",
    opts: { timeoutMs: 50, intervalMs: 10 }
  });
  assert.equal(calls.sign.length, 1);
  assert.equal(calls.provider.length, 1);
  assert.deepEqual(calls.provider[0], {
    method: "eth_sendRawTransaction",
    params: ["0x02beef"]
  });
  assert.equal(calls.callback.length, 1);
  assert.deepEqual(calls.callback[0], {
    requestId: "req-1",
    txHash: expectedHash
  });
  assert.equal(result.requestId, "req-1");
  assert.equal(result.broadcastTxHash, expectedHash);
  assert.equal(result.callbackStatus, "Processing");
});

test("executeRequest rejects mismatched broadcast hash", async () => {
  const wallet = makeWallet({
    canisterClient: {
      async buildSignedEvmTransaction(input) {
        return {
          requestId: input.requestId,
          status: "Processing",
          signedTx: {
            rawTxHex: "0x02beef",
            txHash: "0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            from: "0x1111111111111111111111111111111111111111",
            chainId: 8453,
            nonce: input.nonce,
            gasLimit: input.gasLimit,
            maxFeePerGas: input.maxFeePerGas,
            maxPriorityFeePerGas: input.maxPriorityFeePerGas
          }
        };
      },
      async submitTxHashCallback() {
        throw new Error("should not be called when hash mismatches");
      }
    }
  });

  await assert.rejects(
    () =>
      wallet.executeRequest("req-2", { request: async () => "0xbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb" }, {
        nonce: "1",
        gasLimit: "21000",
        maxFeePerGas: "1000000000",
        maxPriorityFeePerGas: "100000000"
      }),
    /Broadcast tx hash mismatch/
  );
});

test("getWalletBalance returns native and token balances with itemized token failures", async () => {
  const tokenOk = "0x2222222222222222222222222222222222222222";
  const tokenFail = "0x3333333333333333333333333333333333333333";
  const calls = [];
  const wallet = makeWallet();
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

    const result = await wallet.getWalletBalance({
      chainId: 8453,
      rpcUrl: "https://rpc.example",
      tokens: [tokenOk, tokenFail],
      strict: false,
      blockTag: "safe",
    });

    assert.equal(result.walletId, "wallet-1");
    assert.equal(result.evmAddress, "0x1111111111111111111111111111111111111111");
    assert.equal(result.chainId, 8453);
    assert.deepEqual(result.tokenBalances, [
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
    ]);

    assert.equal(result.nativeBalance, "0x64");
    assert.equal(calls[0].method, "eth_getBalance");
    assert.equal(calls[1].method, "eth_call");
    assert.equal(calls[2].method, "eth_call");
    assert.equal(result.blockTag, "safe");
  } finally {
    globalThis.fetch = originalFetch;
  }
});

test("getWalletBalance strict mode throws on token read failures", async () => {
  const tokenFail = "0x3333333333333333333333333333333333333333";
  const wallet = makeWallet();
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
        wallet.getWalletBalance({
          chainId: 8453,
          rpcUrl: "https://rpc.example",
          tokens: [tokenFail],
          strict: true,
        }),
      (error) => {
        assert.equal(error.reasonCode, "token_balance_read_failed");
        assert.equal(error.message, "Token balance read failed for 1 token(s)");
        return true;
      },
    );
  } finally {
    globalThis.fetch = originalFetch;
  }
});

test("getWalletBalance resolves wallet id mismatch by throwing", async () => {
  const wallet = makeWallet();

  await assert.rejects(
    () =>
      wallet.getWalletBalance({
        chainId: 8453,
        rpcUrl: "https://rpc.example",
        tokens: [],
        walletId: "other-wallet",
      }),
    /wallet balance resolved wallet id does not match --wallet-id/i,
  );
});
