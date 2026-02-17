import test from "node:test";
import assert from "node:assert/strict";

import { X402PaymentEngine } from "../dist/src/x402-engine.js";
import {
  PolicyDeniedError,
  ApprovalTimeoutError,
  PaymentFailedError
} from "../dist/src/errors.js";

function toB64(value) {
  return Buffer.from(value, "utf8").toString("base64");
}

test("fetchWithPayment handles 402 and retries with payment header", async () => {
  const calls = [];

  const fetchFn = async (url, init) => {
    calls.push({ url, init });

    if (calls.length === 1) {
      return {
        status: 402,
        ok: false,
        headers: new Headers({
          "Payment-Required": toB64(JSON.stringify({ x402Version: 2, accepts: [] }))
        })
      };
    }

    return {
      status: 200,
      ok: true,
      headers: new Headers({ "X-Payment-Response": "ok" }),
      text: async () => "paid"
    };
  };

  const reported = [];

  const engine = new X402PaymentEngine({
    canisterClient: {
      async submitX402PaymentRequest() {
        return {
          requestId: "req-1",
          status: "Approved",
          policyDecision: "AutoApprove",
          policyExplain: {
            decision: "AutoApprove",
            evaluatedPolicies: [],
            matchedRules: [],
            failedConditions: [],
            reasonCode: "AUTO"
          }
        };
      },
      async buildX402PaymentHeader() {
        return {
          requestId: "req-1",
          status: "SubmittedWithPaymentHeader",
          paymentHeader: "PAYMENT-SIGNATURE: x402v2:aabbcc"
        };
      },
      async submitX402PaymentResult(input) {
        reported.push(input);
        return "PaidAndDelivered";
      },
      async pollForApproval() {
        return "Approved";
      }
    },
    fetchFn,
    defaultFacilitatorUrl: "https://facilitator"
  });

  const result = await engine.fetchWithPayment("wallet-1", "https://api.example.com/resource");
  assert.equal(result.status, 200);
  assert.equal(calls.length, 2);
  assert.equal(calls[1].init.headers.get("Payment-Signature"), "PAYMENT-SIGNATURE: x402v2:aabbcc");
  assert.equal(reported.length, 1);
  assert.equal(reported[0].result, "PaidAndDelivered");
  assert.equal(reported[0].paymentResponse, "ok");
});

test("fetchWithPayment throws policy deny", async () => {
  const engine = new X402PaymentEngine({
    canisterClient: {
      async submitX402PaymentRequest() {
        return {
          requestId: "req-2",
          status: "Rejected",
          policyDecision: "Deny",
          policyExplain: {
            decision: "Deny",
            evaluatedPolicies: [],
            matchedRules: [],
            failedConditions: ["rule-1"],
            reasonCode: "DENY"
          }
        };
      }
    },
    fetchFn: async () => ({
      status: 402,
      ok: false,
      headers: new Headers({ "Payment-Required": toB64("{}") })
    }),
    defaultFacilitatorUrl: "https://facilitator"
  });

  await assert.rejects(
    () => engine.fetchWithPayment("wallet-1", "https://api.example.com/resource"),
    (error) => error instanceof PolicyDeniedError
  );
});

test("fetchWithPayment times out waiting for approval", async () => {
  const engine = new X402PaymentEngine({
    canisterClient: {
      async submitX402PaymentRequest() {
        return {
          requestId: "req-3",
          status: "PendingApproval",
          policyDecision: "Escalate",
          policyExplain: {
            decision: "Escalate",
            evaluatedPolicies: [],
            matchedRules: [],
            failedConditions: [],
            reasonCode: "ESCALATE"
          }
        };
      },
      async pollForApproval() {
        return "PendingApproval";
      }
    },
    fetchFn: async () => ({
      status: 402,
      ok: false,
      headers: new Headers({ "Payment-Required": toB64("{}") })
    }),
    defaultFacilitatorUrl: "https://facilitator",
    approvalPollIntervalMs: 5
  });

  await assert.rejects(
    () =>
      engine.fetchWithPayment("wallet-1", "https://api.example.com/resource", undefined, {
        approvalTimeoutMs: 10
      }),
    (error) => error instanceof ApprovalTimeoutError
  );
});

test("fetchWithPayment reports failed paid attempt and throws", async () => {
  const reported = [];
  let call = 0;

  const engine = new X402PaymentEngine({
    canisterClient: {
      async submitX402PaymentRequest() {
        return {
          requestId: "req-4",
          status: "Approved",
          policyDecision: "AutoApprove",
          policyExplain: {
            decision: "AutoApprove",
            evaluatedPolicies: [],
            matchedRules: [],
            failedConditions: [],
            reasonCode: "AUTO"
          }
        };
      },
      async buildX402PaymentHeader() {
        return {
          requestId: "req-4",
          status: "SubmittedWithPaymentHeader",
          paymentHeader: "PAYMENT-SIGNATURE: x402v2:deadbeef"
        };
      },
      async submitX402PaymentResult(input) {
        reported.push(input);
        return "PaymentFailed";
      },
      async pollForApproval() {
        return "Approved";
      }
    },
    fetchFn: async () => {
      call += 1;
      if (call === 1) {
        return {
          status: 402,
          ok: false,
          headers: new Headers({ "Payment-Required": toB64("{}") })
        };
      }

      return {
        status: 500,
        ok: false,
        headers: new Headers({ "Payment-Response": "error" })
      };
    },
    defaultFacilitatorUrl: "https://facilitator"
  });

  await assert.rejects(
    () => engine.fetchWithPayment("wallet-1", "https://api.example.com/resource"),
    (error) => error instanceof PaymentFailedError
  );

  assert.equal(reported.length, 1);
  assert.equal(reported[0].result, "PaymentFailed");
  assert.equal(reported[0].failureSource, "ProtectedResource");
});

test("fetchWithPayment rejects malformed canister payment header and reports facilitator failure", async () => {
  const reported = [];
  const calls = [];

  const engine = new X402PaymentEngine({
    canisterClient: {
      async submitX402PaymentRequest() {
        return {
          requestId: "req-5",
          status: "Approved",
          policyDecision: "AutoApprove",
          policyExplain: {
            decision: "AutoApprove",
            evaluatedPolicies: [],
            matchedRules: [],
            failedConditions: [],
            reasonCode: "AUTO"
          }
        };
      },
      async buildX402PaymentHeader() {
        return {
          requestId: "req-5",
          status: "SubmittedWithPaymentHeader",
          paymentHeader: "x402v2:not-canonical"
        };
      },
      async submitX402PaymentResult(input) {
        reported.push(input);
        return "PaymentFailed";
      },
      async pollForApproval() {
        return "Approved";
      }
    },
    fetchFn: async (url, init) => {
      calls.push({ url, init });
      return {
        status: 402,
        ok: false,
        headers: new Headers({ "Payment-Required": toB64("{}") })
      };
    },
    defaultFacilitatorUrl: "https://facilitator"
  });

  await assert.rejects(
    () => engine.fetchWithPayment("wallet-1", "https://api.example.com/resource"),
    (error) => error instanceof PaymentFailedError
      && error.failureSource === "Facilitator"
      && /invalid canister payment header format/.test(error.message)
  );

  assert.equal(calls.length, 1);
  assert.equal(reported.length, 1);
  assert.equal(reported[0].result, "PaymentFailed");
  assert.equal(reported[0].failureSource, "Facilitator");
});
