import test from "node:test";
import assert from "node:assert/strict";

import { EvmActions } from "../dist/src/evm-actions.js";

function allowResult() {
  return {
    requestId: "req-1",
    status: "Approved",
    policyDecision: "AutoApprove",
    policyExplain: {
      decision: "AutoApprove",
      evaluatedPolicies: [],
      matchedRules: [],
      failedConditions: [],
      reasonCode: "policy_allow::matched"
    }
  };
}

test("transfer submits eth_sendTransaction intent", async () => {
  const calls = [];
  const actions = new EvmActions({
    canisterClient: {
      async submitRequest(input) {
        calls.push(input);
        return allowResult();
      }
    },
    defaultWalletId: () => "wallet-default"
  });

  await actions.transfer({
    chainId: 8453,
    to: "0x1111111111111111111111111111111111111111",
    amount: "1",
    explanation: "send"
  });

  assert.equal(calls.length, 1);
  assert.equal(calls[0].intent.method, "eth_sendTransaction");
});

test("approve submits eth_sendTransaction intent", async () => {
  const calls = [];
  const actions = new EvmActions({
    canisterClient: {
      async submitRequest(input) {
        calls.push(input);
        return allowResult();
      }
    },
    defaultWalletId: () => "wallet-default"
  });

  await actions.approve({
    chainId: 8453,
    token: "0x2222222222222222222222222222222222222222",
    spender: "0x3333333333333333333333333333333333333333",
    amount: "2",
    explanation: "approve"
  });

  assert.equal(calls.length, 1);
  assert.equal(calls[0].intent.method, "eth_sendTransaction");
});

test("contractCall submits eth_sendTransaction intent", async () => {
  const calls = [];
  const actions = new EvmActions({
    canisterClient: {
      async submitRequest(input) {
        calls.push(input);
        return allowResult();
      }
    },
    defaultWalletId: () => "wallet-default"
  });

  await actions.contractCall({
    chainId: 8453,
    to: "0x4444444444444444444444444444444444444444",
    calldata: "0xabcdef01",
    value: "0",
    explanation: "call"
  });

  assert.equal(calls.length, 1);
  assert.equal(calls[0].intent.method, "eth_sendTransaction");
});
