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
