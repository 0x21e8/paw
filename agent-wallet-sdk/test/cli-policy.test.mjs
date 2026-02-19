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

function createPolicyCommandsStub() {
  return {
    createPolicyCalls: [],
    simulatePolicyCalls: [],
    submitPolicyChangeCalls: [],
    approvePolicyChangeCalls: [],
    async createPolicy(input) {
      this.createPolicyCalls.push(input);
      return { action: "create", input };
    },
    async simulatePolicyDecision(input) {
      this.simulatePolicyCalls.push(input);
      return { action: "simulate", input };
    },
    async submitPolicyChange(input) {
      this.submitPolicyChangeCalls.push(input);
      return { action: "submit", input };
    },
    async approvePolicyChange(changeId, decision) {
      this.approvePolicyChangeCalls.push({ changeId, decision });
      return { action: "decide", changeId, decision };
    },
  };
}

function createSdkStub(policyClient) {
  return {
    AgentWallet: {
      async create() {
        return {
          _debugCanisterClient() {
            return policyClient;
          },
        };
      },
    },
  };
}

test("policy create runs through createPolicy", async () => {
  const policyClient = createPolicyCommandsStub();
  const runtime = { ...BASE_RUNTIME, profile: "ic" };
  const result = await runCliWithRuntime(
    [
      "policy",
      "create",
      "--owner-id",
      "owner-1",
      "--chain-type",
      "Evm",
      "--spec",
      '{"rules":[],"condition_sets":[],"aggregations":[]}',
    ],
    runtime,
    {
      loadSdk: async () => createSdkStub(policyClient),
    },
  );

  assert.equal(result.command, "policy.create");
  assert.deepEqual(result.result.action, "create");
  assert.deepEqual(policyClient.createPolicyCalls, [
    {
      ownerId: "owner-1",
      chainType: "Evm",
      spec: {
        rules: [],
        condition_sets: [],
        aggregations: [],
      },
    },
  ]);
});

test("policy create is denied on non-governance profile", async () => {
  const policyClient = createPolicyCommandsStub();
  const runtime = { ...BASE_RUNTIME, profile: "agent" };

  await assert.rejects(
    () =>
      runCliWithRuntime(
        [
          "policy",
          "create",
          "--owner-id",
          "owner-1",
          "--chain-type",
          "Evm",
          "--spec",
          '{"rules":[],"condition_sets":[],"aggregations":[]}',
        ],
        runtime,
        {
          loadSdk: async () => createSdkStub(policyClient),
        },
      ),
    /requires an operator\/governance profile/i,
  );
});

test("policy simulate parses method and intent", async () => {
  const policyClient = createPolicyCommandsStub();
  const result = await runCliWithRuntime(
    [
      "policy",
      "simulate",
      "--policy-ids",
      "p1,p2",
      "--method",
      "transfer",
      "--intent",
      '{"chainId":1}',
    ],
    BASE_RUNTIME,
    {
      loadSdk: async () => createSdkStub(policyClient),
    },
  );

  assert.equal(result.command, "policy.simulate");
  assert.deepEqual(result.result.input, {
    policyIds: ["p1", "p2"],
    method: "transfer",
    intent: {
      chainId: 1,
    },
  });
});

test("policy simulate is allowed on non-governance profile", async () => {
  const policyClient = createPolicyCommandsStub();
  const runtime = { ...BASE_RUNTIME, profile: "agent" };

  const result = await runCliWithRuntime(
    [
      "policy",
      "simulate",
      "--policy-ids",
      "p1,p2",
      "--method",
      "transfer",
      "--intent",
      '{"chainId":1}',
    ],
    runtime,
    {
      loadSdk: async () => createSdkStub(policyClient),
    },
  );

  assert.equal(result.command, "policy.simulate");
  assert.deepEqual(result.result.input, {
    policyIds: ["p1", "p2"],
    method: "transfer",
    intent: {
      chainId: 1,
    },
  });
});

test("policy change-submit validates and routes to submitPolicyChange", async () => {
  const policyClient = createPolicyCommandsStub();
  const result = await runCliWithRuntime(
    [
      "policy",
      "change-submit",
      "--policy-id",
      "pol-1",
      "--base-version",
      "2",
      "--proposed-spec",
      '{"rules":[],"condition_sets":[],"aggregations":[]}',
      "--explanation",
      "raise spend cap",
    ],
    BASE_RUNTIME,
    {
      loadSdk: async () => createSdkStub(policyClient),
    },
  );

  assert.equal(result.command, "policy.change-submit");
  assert.equal(result.result.action, "submit");
  assert.deepEqual(policyClient.submitPolicyChangeCalls, [
    {
      policyId: "pol-1",
      baseVersion: 2,
      proposedSpec: {
        rules: [],
        condition_sets: [],
        aggregations: [],
      },
      explanation: "raise spend cap",
    },
  ]);
});

test("policy change-submit is denied on non-governance profile", async () => {
  const policyClient = createPolicyCommandsStub();
  const runtime = { ...BASE_RUNTIME, profile: "agent" };

  await assert.rejects(
    () =>
      runCliWithRuntime(
        [
          "policy",
          "change-submit",
          "--policy-id",
          "pol-1",
          "--base-version",
          "2",
          "--proposed-spec",
          '{"rules":[],"condition_sets":[],"aggregations":[]}',
          "--explanation",
          "raise spend cap",
        ],
        runtime,
        {
          loadSdk: async () => createSdkStub(policyClient),
        },
      ),
    /requires an operator\/governance profile/i,
  );
});

test("policy change-decide routes to approvePolicyChange", async () => {
  const policyClient = createPolicyCommandsStub();
  const result = await runCliWithRuntime(
    [
      "policy",
      "change-decide",
      "--change-id",
      "chg-1",
      "--decision",
      "approve",
    ],
    BASE_RUNTIME,
    {
      loadSdk: async () => createSdkStub(policyClient),
    },
  );

  assert.equal(result.command, "policy.change-decide");
  assert.deepEqual(result.result, {
    action: "decide",
    changeId: "chg-1",
    decision: "Approve",
  });
});

test("policy change-decide is denied on non-governance profile", async () => {
  const policyClient = createPolicyCommandsStub();
  const runtime = { ...BASE_RUNTIME, profile: "agent" };

  await assert.rejects(
    () =>
      runCliWithRuntime(
        [
          "policy",
          "change-decide",
          "--change-id",
          "chg-1",
          "--decision",
          "approve",
        ],
        runtime,
        {
          loadSdk: async () => createSdkStub(policyClient),
        },
      ),
    /requires an operator\/governance profile/i,
  );
});

test("policy change-decide rejects invalid decision", async () => {
  const policyClient = createPolicyCommandsStub();

  await assert.rejects(
    () =>
      runCliWithRuntime(
        [
          "policy",
          "change-decide",
          "--change-id",
          "chg-1",
          "--decision",
          "ignore",
        ],
        BASE_RUNTIME,
        {
          loadSdk: async () => createSdkStub(policyClient),
        },
      ),
    /Invalid --decision: expected one of 'approve' or 'reject'/i,
  );
});
