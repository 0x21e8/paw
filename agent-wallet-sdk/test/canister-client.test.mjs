import test from "node:test";
import assert from "node:assert/strict";

import { AgentWalletCanisterClient } from "../dist/src/canister-client.js";
import { CanisterError } from "../dist/src/errors.js";

test("submitX402PaymentRequest normalizes variants", async () => {
  const client = new AgentWalletCanisterClient({
    actor: {
      async submit_x402_payment_request() {
        return {
          Ok: {
            request_id: "req-1",
            status: { PendingApproval: null },
            policy_decision: { Escalate: null },
            policy_explain: {
              decision: { Escalate: null },
              evaluated_policies: ["p1"],
              failed_conditions: [],
              matched_rules: ["r1"],
              reason_code: "ESCALATE"
            }
          }
        };
      }
    }
  });

  const result = await client.submitX402PaymentRequest({
    walletId: "wallet-1",
    explanation: "x402",
    paymentRequiredHeader: "{}",
    resourceOrigin: "https://api.example.com",
    facilitatorUrl: "https://facilitator"
  });

  assert.equal(result.requestId, "req-1");
  assert.equal(result.status, "PendingApproval");
  assert.equal(result.policyDecision, "Escalate");
  assert.equal(result.policyExplain.reasonCode, "ESCALATE");
});

test("submitX402PaymentRequest maps canister error", async () => {
  const client = new AgentWalletCanisterClient({
    actor: {
      async submit_x402_payment_request() {
        return {
          Err: {
            reason_code: "POLICY_DENIED",
            message: "denied"
          }
        };
      }
    }
  });

  await assert.rejects(
    () =>
      client.submitX402PaymentRequest({
        walletId: "wallet-1",
        explanation: "x402",
        paymentRequiredHeader: "{}",
        resourceOrigin: "https://api.example.com",
        facilitatorUrl: "https://facilitator"
      }),
    (error) => {
      assert.ok(error instanceof CanisterError);
      assert.equal(error.reasonCode, "POLICY_DENIED");
      return true;
    }
  );
});

test("submitX402PaymentResult skips callback when request is already terminal", async () => {
  let callbackSubmitted = false;

  const client = new AgentWalletCanisterClient({
    actor: {
      async get_request() {
        return {
          Ok: {
            request: {
              id: "req-3",
              status: { PaidAndDelivered: null },
              policy_decision: { AutoApprove: null },
              terminal_block_number: [],
              terminal_reason: [],
              explanation: "x402",
              created_at_ns: 1n,
              updated_at_ns: 2n,
              wallet_id: "wallet-1",
              tx_hash: [],
              dedup_key: [],
              policy_explain: {
                decision: { AutoApprove: null },
                evaluated_policies: [],
                failed_conditions: [],
                matched_rules: [],
                reason_code: "AUTO"
              },
            },
            audit_events_total: 0n,
            audit_events: [],
          },
        };
      },
      async submit_x402_payment_result() {
        callbackSubmitted = true;
        throw new Error("should not be called when callback is not needed");
      },
    },
  });

  const status = await client.submitX402PaymentResult({
    requestId: "req-3",
    submissionId: "sub-1",
    result: "PaidAndDelivered",
  });

  assert.equal(status, "PaidAndDelivered");
  assert.equal(callbackSubmitted, false);
});

test("submitX402PaymentResult blocks retries outside callback-ready states", async () => {
  let callbackSubmitted = false;

  const client = new AgentWalletCanisterClient({
    actor: {
      async get_request() {
        return {
          Ok: {
            request: {
              id: "req-4",
              status: { Approved: null },
              policy_decision: { AutoApprove: null },
              terminal_block_number: [],
              terminal_reason: [],
              explanation: "x402",
              created_at_ns: 1n,
              updated_at_ns: 2n,
              wallet_id: "wallet-1",
              tx_hash: [],
              dedup_key: [],
              policy_explain: {
                decision: { AutoApprove: null },
                evaluated_policies: [],
                failed_conditions: [],
                matched_rules: [],
                reason_code: "AUTO"
              },
            },
            audit_events_total: 0n,
            audit_events: [],
          },
        };
      },
      async submit_x402_payment_result() {
        callbackSubmitted = true;
        return { Ok: "Processing" };
      },
    },
  });

  await assert.rejects(
    () =>
      client.submitX402PaymentResult({
        requestId: "req-4",
        submissionId: "sub-1",
        result: "PaidAndDelivered",
      }),
    (error) => {
      assert.equal(error.reasonCode, "state_ambiguous_retry_blocked");
      return true;
    },
  );

  assert.equal(callbackSubmitted, false);
});

test("submitX402PaymentResult propagates replay conflict for duplicate submissionId", async () => {
  let attempts = 0;

  const client = new AgentWalletCanisterClient({
    actor: {
      async get_request() {
        return {
          Ok: {
            request: {
              id: "req-replay",
              status: { SubmittedWithPaymentHeader: null },
              policy_decision: { AutoApprove: null },
              terminal_block_number: [],
              terminal_reason: [],
              explanation: "x402 replay",
              created_at_ns: 1n,
              updated_at_ns: 2n,
              wallet_id: "wallet-1",
              tx_hash: [],
              dedup_key: [],
              policy_explain: {
                decision: { AutoApprove: null },
                evaluated_policies: [],
                failed_conditions: [],
                matched_rules: [],
                reason_code: "AUTO",
              },
            },
            audit_events_total: 0n,
            audit_events: [],
          },
        };
      },
      async submit_x402_payment_result() {
        attempts += 1;
        if (attempts === 1) {
          return { Ok: "PaidAndDelivered" };
        }

        return {
          Err: {
            reason_code: "x402_result_replay",
            message: "x402 payment result replay",
          },
        };
      },
    },
  });

  const first = await client.submitX402PaymentResult({
    requestId: "req-replay",
    submissionId: "sub-dup",
    result: "PaidAndDelivered",
  });

  assert.equal(first, "PaidAndDelivered");

  await assert.rejects(
    () =>
      client.submitX402PaymentResult({
        requestId: "req-replay",
        submissionId: "sub-dup",
        result: "PaidAndDelivered",
      }),
    (error) => error instanceof CanisterError && error.reasonCode === "x402_result_replay",
  );

  assert.equal(attempts, 2);
});

test("getRequest unwraps option fields", async () => {
  const client = new AgentWalletCanisterClient({
    actor: {
      async get_request() {
        return {
          Ok: {
            request: {
              id: "r1",
              status: { Created: null },
              policy_decision: { AutoApprove: null },
              terminal_block_number: [321n],
              explanation: "explain",
              signed_payload: [],
              terminal_reason: [],
              agent_principal: "aaaaa-aa",
              updated_at_ns: 2n,
              x402_payment: [],
              policy_explain: {
                decision: { AutoApprove: null },
                evaluated_policies: [],
                failed_conditions: [],
                matched_rules: [],
                reason_code: "AUTO"
              },
              spend_hold_released_at_ns: [],
              created_at_ns: 1n,
              intent: {
                evm: { Transfer: { to: "0x1", token: [], amount: "1" } },
                method: "eth_sendTransaction",
                chain_id: 8453n
              },
              dedup_key: [],
              tx_hash: ["0xabc"],
              wallet_id: "wallet-1",
              submitted_by: "aaaaa-aa"
            },
            audit_events_total: 0n,
            audit_events: []
          }
        };
      }
    }
  });

  const result = await client.getRequest("r1");
  assert.equal(result.request.status, "Created");
  assert.equal(result.request.txHash, "0xabc");
  assert.equal(result.request.terminalBlockNumber, 321n);
  assert.equal(result.request.dedupKey, undefined);
});

test("createPolicy normalizes policy head and version", async () => {
  const client = new AgentWalletCanisterClient({
    actor: {
      async create_policy(input) {
        assert.equal(input.chain_type.Evm, null);
        return {
          Ok: {
            head: {
              policy_id: "pol-1",
              owner_id: "aaaaa-aa",
              created_by: "aaaaa-aa",
              created_by_delegated_agent: false,
              chain_type: { Evm: null },
              status: { Active: null },
              active_version: 1n,
              created_at_ns: 10n,
              updated_at_ns: 10n
            },
            version: {
              policy_id: "pol-1",
              version: 1n,
              spec: {
                rules: [],
                condition_sets: [],
                aggregations: []
              },
              created_by: "aaaaa-aa",
              created_by_delegated_agent: false,
              created_at_ns: 10n
            }
          }
        };
      }
    }
  });

  const created = await client.createPolicy({
    ownerId: "aaaaa-aa",
    spec: {
      rules: [],
      conditionSets: [],
      aggregations: []
    }
  });

  assert.equal(created.head.policyId, "pol-1");
  assert.equal(created.head.status, "Active");
  assert.equal(created.version.version, 1n);
  assert.equal(created.version.spec.rules.length, 0);
});

test("setWalletPolicyBinding maps canister error", async () => {
  const client = new AgentWalletCanisterClient({
    actor: {
      async set_wallet_policy_binding() {
        return {
          Err: {
            reason_code: "unauthorized_wallet_owner",
            message: "caller is not wallet owner"
          }
        };
      }
    }
  });

  await assert.rejects(
    () =>
      client.setWalletPolicyBinding({
        walletId: "wlt-1",
        policyIds: ["pol-1"]
      }),
    (error) => {
      assert.ok(error instanceof CanisterError);
      assert.equal(error.reasonCode, "unauthorized_wallet_owner");
      return true;
    }
  );
});

test("simulatePolicyDecision normalizes explain payload", async () => {
  const client = new AgentWalletCanisterClient({
    actor: {
      async simulate_policy_decision() {
        return {
          Ok: {
            decision: { Escalate: null },
            evaluated_policies: ["pol-1"],
            failed_conditions: ["allow::tx.amount::lte"],
            matched_rules: ["pol-1::allow"],
            reason_code: "policy_escalate::allow_requires_approval"
          }
        };
      }
    }
  });

  const explain = await client.simulatePolicyDecision({
    policyIds: ["pol-1"],
    method: "eth_sendTransaction",
    intent: {
      method: "eth_sendTransaction",
      chainId: 8453,
      evm: {
        kind: "Transfer",
        to: "0x1111111111111111111111111111111111111111",
        amount: "1"
      }
    }
  });

  assert.equal(explain.decision, "Escalate");
  assert.deepEqual(explain.evaluatedPolicies, ["pol-1"]);
});

test("buildSignedEvmTransaction normalizes signed tx response", async () => {
  const client = new AgentWalletCanisterClient({
    actor: {
      async build_signed_evm_transaction(input) {
        assert.deepEqual(input, {
          request_id: "req-42",
          nonce: "7",
          gas_limit: "21000",
          max_fee_per_gas: "1000000000",
          max_priority_fee_per_gas: "100000000"
        });
        return {
          Ok: {
            request_id: "req-42",
            status: { Processing: null },
            signed_tx: {
              raw_tx_hex: "0x02abcd",
              tx_hash: "0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
              from: "0x1111111111111111111111111111111111111111",
              chain_id: 8453n,
              nonce: "7",
              gas_limit: "21000",
              max_fee_per_gas: "1000000000",
              max_priority_fee_per_gas: "100000000"
            }
          }
        };
      }
    }
  });

  const signed = await client.buildSignedEvmTransaction({
    requestId: "req-42",
    nonce: "7",
    gasLimit: "21000",
    maxFeePerGas: "1000000000",
    maxPriorityFeePerGas: "100000000"
  });

  assert.equal(signed.requestId, "req-42");
  assert.equal(signed.status, "Processing");
  assert.equal(signed.signedTx.rawTxHex, "0x02abcd");
  assert.equal(
    signed.signedTx.txHash,
    "0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
  );
  assert.equal(signed.signedTx.chainId, 8453);
});
