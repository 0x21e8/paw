import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs/promises";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { runCliWithRuntime } from "../dist/src/agent-wallet-cli.js";

const BASE_RUNTIME = Object.freeze({
  canisterId: "ryjl3-tyaaa-aaaaa-aaaba-cai",
  host: "https://icp-api.io",
  identityPath: "./agent-identity.json",
  timeoutMs: 300_000,
  pollIntervalMs: 2_000,
  rpcUrl: "https://rpc.example",
});

function createTempIdentityWorkspace() {
  const directory = mkdtempSync(path.join(tmpdir(), "agent-wallet-cli-"));
  return {
    directory,
    identityPath: path.join(directory, "agent-identity.json"),
    cleanup() {
      rmSync(directory, { recursive: true, force: true });
    },
  };
}

function requestJournalPath(identityPath) {
  return `${identityPath}.agent-wallet-run-journal.json`;
}

function buildRequestState(requestId, status) {
  return {
    request: {
      id: requestId,
      status,
      policyDecision: "AutoApprove",
      policyExplain: {
        decision: "AutoApprove",
        evaluatedPolicies: [],
        matchedRules: [],
        failedConditions: [],
        reasonCode: "AUTO",
      },
      explanation: "test",
      createdAtNs: 1n,
      updatedAtNs: 2n,
      walletId: "wallet-1",
      dedupKey: "dedup-1",
      txHash: "0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
      terminalBlockNumber: undefined,
    },
    auditEvents: [],
  };
}

function createWalletStub(options = {}) {
  const calls = [];
  const requestStates = new Map(Object.entries(options.requestStates ?? {}));
  const requestStateSequences = options.requestStateSequences ?? {};
  const requestStateCalls = {};

  for (const [requestId, sequence] of Object.entries(requestStateSequences)) {
    requestStateCalls[requestId] = 0;
    if (!requestStates.has(requestId)) {
      requestStates.set(requestId, buildRequestState(requestId, "Created"));
    }
  }

  if (!requestStates.has("req-1")) {
    requestStates.set("req-1", buildRequestState("req-1", options.initialStatus ?? "Approved"));
  }

  const wallet = {
    async getWalletInfo() {
      calls.push({ method: "getWalletInfo" });
      return {
        walletId: "wallet-1",
        evmAddress: "0x1111111111111111111111111111111111111111",
      };
    },
    async getRequest(requestId) {
      calls.push({ method: "getRequest", requestId });

      const sequence = requestStateSequences[requestId];
      if (sequence) {
        const index = requestStateCalls[requestId] ?? 0;
        requestStateCalls[requestId] = index + 1;
        if (index < sequence.length) {
          requestStates.set(requestId, sequence[index]);
        }
      }

      const requestState = requestStates.get(requestId);
      if (!requestState) {
        const error = new Error(`request not found: ${requestId}`);
        error.reasonCode = "not_found";
        throw error;
      }

      return requestState;
    },
    async listWalletRequests(walletId) {
      calls.push({ method: "listWalletRequests", walletId });
      const requestList = [...requestStates.values()].filter(
        (entry) => entry.request.walletId === walletId,
      );
      return {
        total: BigInt(requestList.length),
        items: requestList.map((entry) => entry.request),
      };
    },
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
      return {
        getRequest: wallet.getRequest.bind(wallet),
        listWalletRequests: wallet.listWalletRequests.bind(wallet),
      };
    },
  };

  return { wallet, calls };
}

function createSdkStub(options = {}) {
  const stub = createWalletStub(options);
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

test("request get returns state-aware recovery payload", async () => {
  const request = buildRequestState("req-1", "Approved");
  const { sdk, calls } = createSdkStub({
    requestStates: {
      "req-1": request,
    },
  });

  const result = await runCliWithRuntime(
    ["request", "get", "--request-id", "req-1"],
    BASE_RUNTIME,
    { loadSdk: async () => sdk },
  );

  assert.equal(result.command, "request.get");
  assert.equal(result.result.request.id, "req-1");
  assert.equal(result.result.nextAction, "tx submit-network");
  assert.equal(result.result.resumable, true);
  assert.equal(calls[0].method, "getRequest");
});

test("request get can resolve request-id by dedup key", async () => {
  const request = buildRequestState("req-1", "Approved");
  request.request.dedupKey = "dedup-special";
  const { sdk } = createSdkStub({
    requestStates: {
      "req-1": request,
    },
  });

  const result = await runCliWithRuntime(
    ["request", "get", "--dedup-key", "dedup-special"],
    BASE_RUNTIME,
    { loadSdk: async () => sdk },
  );

  assert.equal(result.command, "request.get");
  assert.equal(result.result.request.id, "req-1");
});

test("request wait polls until non-pending state", async () => {
  const { sdk } = createSdkStub({
    requestStateSequences: {
      "req-1": [
        buildRequestState("req-1", "PendingApproval"),
        buildRequestState("req-1", "Approved"),
      ],
    },
  });
  const shortRuntime = { ...BASE_RUNTIME, timeoutMs: 5_000, pollIntervalMs: 1 };

  const result = await runCliWithRuntime(
    ["request", "wait", "--request-id", "req-1"],
    shortRuntime,
    { loadSdk: async () => sdk },
  );

  assert.equal(result.command, "request.wait");
  assert.equal(result.result.request.status, "Approved");
  assert.equal(result.result.nextAction, "tx submit-network");
});

test("request resume executes tx submit when request is approved", async () => {
  const { sdk, calls } = createSdkStub({
    requestStates: {
      "req-1": buildRequestState("req-1", "Approved"),
    },
  });

  const result = await runCliWithRuntime(
    [
      "request",
      "resume",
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
  );

  assert.equal(result.command, "request.resume");
  assert.equal(result.result.status, "Processing");
  assert.equal(calls.some((entry) => entry.method === "executeRequest"), true);
});

test("request resume is no-op when request is terminal and returns non-resumable state", async () => {
  const { sdk } = createSdkStub({
    requestStates: {
      "req-1": buildRequestState("req-1", "Rejected"),
    },
  });

  const result = await runCliWithRuntime(
    ["request", "resume", "--request-id", "req-1"],
    BASE_RUNTIME,
    { loadSdk: async () => sdk },
  );

  assert.equal(result.command, "request.resume");
  assert.equal(result.result.resumable, false);
  assert.equal(result.result.nextAction, undefined);
});

test("request resume can recover context from local run journal", async () => {
  const workspace = createTempIdentityWorkspace();
  const runtime = {
    ...BASE_RUNTIME,
    identityPath: workspace.identityPath,
    traceId: "trc_resume_journal",
  };

  try {
    const { sdk } = createSdkStub({
      requestStates: {
        "req-1": buildRequestState("req-1", "Approved"),
      },
    });

    const getResult = await runCliWithRuntime(
      ["request", "get", "--request-id", "req-1"],
      runtime,
      { loadSdk: async () => sdk },
    );
    assert.equal(getResult.command, "request.get");
    assert.equal(getResult.result.nextAction, "tx submit-network");

    const journalRaw = await fs.readFile(requestJournalPath(runtime.identityPath), "utf8");
    const journal = JSON.parse(journalRaw);
    assert.equal(journal.requestId, "req-1");
    assert.equal(journal.dedupKey, "dedup-1");
    assert.equal(journal.traceId, "trc_resume_journal");
    const mode = (await fs.stat(requestJournalPath(runtime.identityPath))).mode & 0o777;
    assert.equal(mode, 0o600);

    const resumed = await runCliWithRuntime(
      [
        "request",
        "resume",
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
      runtime,
      { loadSdk: async () => sdk },
    );

    assert.equal(resumed.command, "request.resume");
    assert.equal(resumed.result.status, "Processing");
  } finally {
    workspace.cleanup();
  }
});

test("request resume rejects stale run journal entries", async () => {
  const workspace = createTempIdentityWorkspace();

  try {
    const runtime = {
      ...BASE_RUNTIME,
      identityPath: workspace.identityPath,
      traceId: "trc_resume_current",
    };
    const { sdk } = createSdkStub({
      requestStates: {
        "req-1": buildRequestState("req-1", "Approved"),
      },
    });

    await runCliWithRuntime(
      ["request", "get", "--request-id", "req-1"],
      runtime,
      { loadSdk: async () => sdk },
    );

    await assert.rejects(
      () =>
        runCliWithRuntime(
          [
            "request",
            "resume",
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
          {
            ...runtime,
            traceId: "trc_resume_other",
          },
          { loadSdk: async () => sdk },
        ),
      /active matching request journal entry/i,
    );
  } finally {
    workspace.cleanup();
  }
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
