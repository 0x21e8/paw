import test from "node:test";
import assert from "node:assert/strict";
import { runCliWithRuntime } from "../dist/src/agent-wallet-cli.js";

const BASE_RUNTIME = Object.freeze({
  canisterId: "ryjl3-tyaaa-aaaaa-aaaba-cai",
  host: "https://icp-api.io",
  identityPath: "./agent-identity.json",
  timeoutMs: 300_000,
  pollIntervalMs: 2_000,
  rpcUrl: "https://rpc.example",
});

function createWalletStub() {
  const calls = [];
  const wallet = {
    async send(input) {
      calls.push({ method: "send", input });
      return {
        requestId: "req-1",
        status: "Approved",
        policyDecision: "AutoApprove",
        policyExplain: {
          decision: "AutoApprove",
          evaluatedPolicies: [],
          matchedRules: [],
          failedConditions: [],
          reasonCode: "AUTO",
        },
      };
    },
    async waitForApproval(requestId, options) {
      calls.push({ method: "waitForApproval", requestId, options });
      return "Approved";
    },
    async executeRequest(requestId, provider, envelopeOptions, options = {}) {
      calls.push({
        method: "executeRequest",
        requestId,
        providerUrl: provider && typeof provider.request === "function" ? "provided" : "missing",
        envelopeOptions,
        options,
      });

      return {
        requestId,
        signedTx: {
          rawTxHex: "0x02beef",
          txHash: "0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
          from: "0x1111111111111111111111111111111111111111",
          chainId: 8453,
          nonce: envelopeOptions.nonce,
          gasLimit: envelopeOptions.gasLimit,
          maxFeePerGas: envelopeOptions.maxFeePerGas,
          maxPriorityFeePerGas: envelopeOptions.maxPriorityFeePerGas,
        },
        broadcastTxHash: "0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        callbackStatus: "Processing",
      };
    },
    async buildSignedEvmTransaction(input) {
      calls.push({ method: "buildSignedEvmTransaction", input });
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
          maxPriorityFeePerGas: input.maxPriorityFeePerGas,
        },
      };
    },
    async submitTxHash(requestId, txHash) {
      calls.push({ method: "submitTxHash", requestId, txHash });
      return "Processing";
    },
    async submitTxFinality(input) {
      calls.push({ method: "submitTxFinality", ...input });
      return input.status;
    },
    _debugCanisterClient() {
      return {};
    },
  };

  return { wallet, calls };
}

function createSdkStub() {
  const stub = createWalletStub();
  return {
    wallet: stub.wallet,
    calls: stub.calls,
    sdk: {
      AgentWallet: {
        async create() {
          return stub.wallet;
        },
      },
    },
  };
}

test("send requires --dedup-key when not available from runtime", async () => {
  const { sdk } = createSdkStub();

  await assert.rejects(
    () =>
      runCliWithRuntime(
        [
          "send",
          "--chain-id",
          "8453",
          "--to",
          "0x1111111111111111111111111111111111111111",
          "--amount",
          "1",
          "--explanation",
          "v1",
        ],
        BASE_RUNTIME,
        { loadSdk: async () => sdk },
      ),
    /send requires --dedup-key/i,
  );
});

test("send submits transfer intent and returns transfer result", async () => {
  const { sdk, calls } = createSdkStub();

  const result = await runCliWithRuntime(
    [
      "send",
      "--chain-id",
      "8453",
      "--to",
      "0x1111111111111111111111111111111111111111",
      "--amount",
      "1.23",
      "--explanation",
      "pay",
      "--dedup-key",
      "dedup-1",
    ],
    BASE_RUNTIME,
    {
      loadSdk: async () => sdk,
    },
  );

  assert.equal(result.command, "send");
  assert.equal(result.result.intentType, "Transfer");
  assert.equal(result.result.requestId, "req-1");
  assert.equal(result.result.status, "Approved");
  assert.equal(result.result.policyDecision, "AutoApprove");
  assert.equal(calls[0].method, "send");
});

test("send with execution options waits, signs, and broadcasts when configured", async () => {
  const { sdk, calls } = createSdkStub();

  const result = await runCliWithRuntime(
    [
      "send",
      "--chain-id",
      "8453",
      "--to",
      "0x1111111111111111111111111111111111111111",
      "--amount",
      "1.23",
      "--explanation",
      "pay",
      "--dedup-key",
      "dedup-1",
      "--wait-for-approval",
      "--approval-timeout-ms",
      "5000",
      "--nonce",
      "9",
      "--gas-limit",
      "21000",
      "--max-fee-per-gas",
      "1000000000",
      "--max-priority-fee-per-gas",
      "100000000",
    ],
    BASE_RUNTIME,
    {
      loadSdk: async () => sdk,
    },
  );

  assert.equal(result.command, "send");
  assert.equal(result.result.intentType, "Transfer");
  assert.equal(result.result.broadcastTxHash, "0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
  assert.equal(result.result.status, "Processing");
  assert.equal(calls[0].method, "send");
  assert.equal(calls[1].method, "executeRequest");
  assert.equal(calls[1].options?.waitForApproval?.timeoutMs, 5000);
});

test("tx submit-network delegates to execute flow", async () => {
  const { sdk, calls } = createSdkStub();

  const result = await runCliWithRuntime(
    [
      "tx",
      "submit-network",
      "--request-id",
      "req-1",
      "--rpc-url",
      "https://rpc.example",
      "--nonce",
      "9",
      "--gas-limit",
      "21000",
      "--max-fee-per-gas",
      "1000000000",
      "--max-priority-fee-per-gas",
      "100000000",
    ],
    BASE_RUNTIME,
    {
      loadSdk: async () => sdk,
    },
  );

  assert.equal(result.command, "tx.submit-network");
  assert.equal(result.result.broadcastTxHash, "0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
  assert.equal(result.result.status, "Processing");
  assert.equal(calls.length, 1);
  assert.equal(calls[0].method, "executeRequest");
  assert.equal(calls[0].requestId, "req-1");
});

test("tx sign delegates to signing flow", async () => {
  const { sdk, calls } = createSdkStub();

  const result = await runCliWithRuntime(
    [
      "tx",
      "sign",
      "--request-id",
      "req-1",
      "--nonce",
      "9",
      "--gas-limit",
      "21000",
      "--max-fee-per-gas",
      "1000000000",
      "--max-priority-fee-per-gas",
      "100000000",
    ],
    BASE_RUNTIME,
    {
      loadSdk: async () => sdk,
    },
  );

  assert.equal(result.command, "tx.sign");
  assert.equal(result.result.requestId, "req-1");
  assert.equal(result.result.status, "Processing");
  assert.equal(result.result.signedTx.rawTxHex, "0x02beef");
  assert.equal(calls[0].method, "buildSignedEvmTransaction");
  assert.equal(calls[0].input.nonce, "9");
});

test("tx send-raw delegates to RPC broadcast flow", async () => {
  const { sdk, calls } = createSdkStub();
  const previousFetch = globalThis.fetch;
  globalThis.fetch = async () => ({
    ok: true,
    json: async () => ({ result: "0xfeed" }),
    text: async () => "",
  });
  try {
    const result = await runCliWithRuntime(
      [
        "tx",
        "send-raw",
        "--rpc-url",
        "https://rpc.example",
        "--raw-tx-hex",
        "0xdeadbeef",
      ],
      BASE_RUNTIME,
      {
        loadSdk: async () => sdk,
      },
    );

    assert.equal(result.command, "tx.send-raw");
    assert.equal(result.result.txHash, "0xfeed");
    assert.equal(calls.length, 0);
  } finally {
    globalThis.fetch = previousFetch;
  }

});

test("tx callback-hash submits tx hash callback", async () => {
  const { sdk, calls } = createSdkStub();

  const result = await runCliWithRuntime(
    [
      "tx",
      "callback-hash",
      "--request-id",
      "req-1",
      "--tx-hash",
      "0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    ],
    BASE_RUNTIME,
    {
      loadSdk: async () => sdk,
    },
  );

  assert.equal(result.command, "tx.callback-hash");
  assert.equal(result.result.status, "Processing");
  assert.equal(result.result.callbackStatus, "Processing");
  assert.equal(calls[0].method, "submitTxHash");
  assert.equal(calls[0].txHash, "0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
});

test("tx callback-finality submits finality callback", async () => {
  const { sdk, calls } = createSdkStub();

  const result = await runCliWithRuntime(
    [
      "tx",
      "callback-finality",
      "--request-id",
      "req-1",
      "--status",
      "Confirmed",
      "--block-number",
      "123",
      "--reason",
      "finalized",
    ],
    BASE_RUNTIME,
    {
      loadSdk: async () => sdk,
    },
  );

  assert.equal(result.command, "tx.callback-finality");
  assert.equal(result.result.status, "Confirmed");
  assert.equal(result.result.finalityStatus, "Confirmed");
  assert.equal(calls[0].method, "submitTxFinality");
  assert.equal(calls[0].blockNumber, 123n);
  assert.equal(calls[0].reason, "finalized");
});

test("execute command is unsupported after tx submit-network migration", async () => {
  const { sdk } = createSdkStub();

  await assert.rejects(
    runCliWithRuntime(
      [
        "execute",
        "--request-id",
        "req-1",
        "--rpc-url",
        "https://rpc.example",
        "--nonce",
        "9",
        "--gas-limit",
        "21000",
        "--max-fee-per-gas",
        "1000000000",
        "--max-priority-fee-per-gas",
        "100000000",
      ],
      BASE_RUNTIME,
      { loadSdk: async () => sdk },
    ),
    /Unknown command: execute/i,
  );
});
