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

function paymentRequiredWithFacilitator(facilitatorUrl) {
  return toB64(
    JSON.stringify({
      x402Version: 2,
      facilitator: facilitatorUrl,
      accepts: [],
    }),
  );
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
          "Payment-Required": toB64(JSON.stringify({ x402Version: 2, accepts: [] })),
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

test("fetchWithPayment reuses callback submissionId for repeated request resume", async () => {
  const callbackSubmissions = [];
  const requestStatuses = {
    id: "req-10",
    status: { SubmittedWithPaymentHeader: null },
    policy_decision: { AutoApprove: null },
    policy_explain: {
      decision: { AutoApprove: null },
      evaluated_policies: [],
      failed_conditions: [],
      matched_rules: [],
      reason_code: "AUTO",
    },
    terminal_block_number: [],
    explanation: "x402 resume",
    created_at_ns: 1n,
    updated_at_ns: 2n,
    wallet_id: "wallet-1",
    tx_hash: [],
    dedup_key: [],
  };

  let fetchCalls = 0;

  const engine = new X402PaymentEngine({
    canisterClient: {
      async submitX402PaymentRequest() {
        return {
          requestId: "req-10",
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
      async buildX402PaymentHeader() {
        return {
          requestId: "req-10",
          status: "SubmittedWithPaymentHeader",
          paymentHeader: "PAYMENT-SIGNATURE: x402v2:deadbeef",
        };
      },
      async getRequest() {
        return {
          request: requestStatuses,
          auditEventsTotal: 0n,
          auditEvents: [],
        };
      },
      async submitX402PaymentResult(input) {
        callbackSubmissions.push(input);
        return "PaidAndDelivered";
      },
      async pollForApproval() {
        return "Approved";
      },
    },
    fetchFn: async (url, init) => {
      fetchCalls += 1;

      if (fetchCalls % 2 === 1) {
        return {
          status: 402,
          ok: false,
          headers: new Headers({ "Payment-Required": toB64("{}") }),
        };
      }

      return {
        status: 200,
        ok: true,
        headers: new Headers({ "X-Payment-Response": "ok" }),
        text: async () => "paid",
      };
    },
    defaultFacilitatorUrl: "https://facilitator",
  });

  const firstResult = await engine.fetchWithPayment("wallet-1", "https://api.example.com/resource");
  const secondResult = await engine.fetchWithPayment("wallet-1", "https://api.example.com/resource");

  assert.equal(firstResult.status, 200);
  assert.equal(secondResult.status, 200);
  assert.equal(callbackSubmissions.length, 2);
  assert.equal(callbackSubmissions[0].submissionId, callbackSubmissions[1].submissionId);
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

test("fetchWithPayment validates challenge facilitator in challenge-required mode", async () => {
  const submitted = [];
  const engine = new X402PaymentEngine({
    canisterClient: {
      async submitX402PaymentRequest(input) {
        submitted.push(input);
        return {
          requestId: "req-6",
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
      async buildX402PaymentHeader() {
        return {
          requestId: "req-6",
          status: "SubmittedWithPaymentHeader",
          paymentHeader: "PAYMENT-SIGNATURE: x402v2:aabbcc",
        };
      },
      async submitX402PaymentResult() {
        return "PaidAndDelivered";
      },
      async pollForApproval() {
        return "Approved";
      },
    },
    fetchFn: async (url, init) => {
      const firstCall = typeof url === "string" && init === undefined ? "first" : "second";
      if (firstCall === "first" && !submitted.length) {
        return {
          status: 402,
          ok: false,
          headers: new Headers({
            "Payment-Required": paymentRequiredWithFacilitator("https://facilitator.allowed"),
          }),
        };
      }

      return {
        status: 200,
        ok: true,
        headers: new Headers({ "X-Payment-Response": "ok" }),
        text: async () => "paid",
      };
    },
    defaultFacilitatorUrl: "https://facilitator.default",
    allowedFacilitatorUrls: ["https://facilitator.allowed"],
    requireChallengeFacilitator: true,
  });

  const result = await engine.fetchWithPayment("wallet-1", "https://api.example.com/resource");
  assert.equal(result.status, 200);
  assert.equal(submitted.length, 1);
  assert.equal(submitted[0].facilitatorUrl, "https://facilitator.allowed");
});

test("fetchWithPayment ignores facilitator override when challenge provides allowed facilitator", async () => {
  const submitted = [];
  const engine = new X402PaymentEngine({
    canisterClient: {
      async submitX402PaymentRequest(input) {
        submitted.push(input);
        return {
          requestId: "req-7",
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
      async buildX402PaymentHeader() {
        return {
          requestId: "req-7",
          status: "SubmittedWithPaymentHeader",
          paymentHeader: "PAYMENT-SIGNATURE: x402v2:aabbcc",
        };
      },
      async submitX402PaymentResult() {
        return "PaidAndDelivered";
      },
      async pollForApproval() {
        return "Approved";
      },
    },
    fetchFn: async (url, init) => {
      if (!submitted.length) {
        return {
          status: 402,
          ok: false,
          headers: new Headers({
            "Payment-Required": paymentRequiredWithFacilitator("https://facilitator.allowed"),
          }),
        };
      }

      return {
        status: 200,
        ok: true,
        headers: new Headers({ "X-Payment-Response": "ok" }),
        text: async () => "paid",
      };
    },
    defaultFacilitatorUrl: "https://facilitator.default",
    allowedFacilitatorUrls: ["https://facilitator.allowed"],
    requireChallengeFacilitator: true,
  });

  const result = await engine.fetchWithPayment(
    "wallet-1",
    "https://api.example.com/resource",
    undefined,
    { facilitatorUrl: "https://facilitator.override" },
  );

  assert.equal(result.status, 200);
  assert.equal(submitted.length, 1);
  assert.equal(submitted[0].facilitatorUrl, "https://facilitator.allowed");
});

test("fetchWithPayment normalizes facilitator URLs before allowlist match", async () => {
  const submitted = [];
  const engine = new X402PaymentEngine({
    canisterClient: {
      async submitX402PaymentRequest(input) {
        submitted.push(input);
        return {
          requestId: "req-8b",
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
      async buildX402PaymentHeader() {
        return {
          requestId: "req-8b",
          status: "SubmittedWithPaymentHeader",
          paymentHeader: "PAYMENT-SIGNATURE: x402v2:aabbcc",
        };
      },
      async submitX402PaymentResult() {
        return "PaidAndDelivered";
      },
      async pollForApproval() {
        return "Approved";
      },
    },
    fetchFn: async (url, init) => {
      if (!init || init.headers === undefined) {
        return {
          status: 402,
          ok: false,
          headers: new Headers({
            "Payment-Required": paymentRequiredWithFacilitator("https://facilitator.allowed/"),
          }),
        };
      }

      return {
        status: 200,
        ok: true,
        headers: new Headers({ "X-Payment-Response": "ok" }),
        text: async () => "ok",
      };
    },
    defaultFacilitatorUrl: "https://facilitator.default",
    allowedFacilitatorUrls: ["https://facilitator.allowed"],
    requireChallengeFacilitator: false,
  });

  const result = await engine.fetchWithPayment(
    "wallet-1",
    "https://api.example.com/resource",
  );

  assert.equal(result.status, 200);
  assert.equal(submitted.length, 1);
  assert.equal(submitted[0].facilitatorUrl, "https://facilitator.allowed/");
});

test("fetchWithPayment rejects untrusted facilitator from challenge", async () => {
  const engine = new X402PaymentEngine({
    canisterClient: {
      async submitX402PaymentRequest() {
        throw new Error("should not call canister for untrusted challenge");
      },
      async buildX402PaymentHeader() {
        throw new Error("should not call canister for untrusted challenge");
      },
      async submitX402PaymentResult() {
        throw new Error("should not call canister for untrusted challenge");
      },
      async pollForApproval() {
        return "Approved";
      },
    },
    fetchFn: async () => ({
      status: 402,
      ok: false,
      headers: new Headers({
        "Payment-Required": paymentRequiredWithFacilitator("https://facilitator.untrusted"),
      }),
    }),
    allowedFacilitatorUrls: ["https://facilitator.allowed"],
    requireChallengeFacilitator: true,
    defaultFacilitatorUrl: "https://facilitator.default",
  });

  await assert.rejects(
    () => engine.fetchWithPayment("wallet-1", "https://api.example.com/resource"),
    (error) =>
      error instanceof PaymentFailedError
      && error.reasonCode === "x402_facilitator_not_allowed",
  );
});

test("fetchWithPayment requires challenge facilitator in challenge-required mode", async () => {
  const engine = new X402PaymentEngine({
    canisterClient: {
      async submitX402PaymentRequest() {
        throw new Error("should not call canister without challenge facilitator");
      },
      async buildX402PaymentHeader() {
        throw new Error("should not call canister without challenge facilitator");
      },
      async submitX402PaymentResult() {
        throw new Error("should not call canister without challenge facilitator");
      },
      async pollForApproval() {
        return "Approved";
      },
    },
    fetchFn: async () => ({
      status: 402,
      ok: false,
      headers: new Headers({ "Payment-Required": toB64("{}") }),
    }),
    defaultFacilitatorUrl: "https://facilitator.default",
    requireChallengeFacilitator: true,
  });

  await assert.rejects(
    () => engine.fetchWithPayment("wallet-1", "https://api.example.com/resource"),
    (error) =>
      error instanceof PaymentFailedError
      && error.reasonCode === "x402_facilitator_not_allowed"
      && error.message.includes("x402 facilitator must be provided in payment challenge metadata"),
  );
});

test("fetchWithPayment skips callback when request is already in terminal callback state", async () => {
  const callbackCalls = [];

  const engine = new X402PaymentEngine({
    canisterClient: {
      async submitX402PaymentRequest() {
        return {
          requestId: "req-8",
          status: "Approved",
          policyDecision: "AutoApprove",
          policyExplain: {
            decision: "AutoApprove",
            evaluatedPolicies: [],
            failedConditions: [],
            matchedRules: [],
            reasonCode: "AUTO",
          },
        };
      },
      async buildX402PaymentHeader() {
        return {
          requestId: "req-8",
          status: "SubmittedWithPaymentHeader",
          paymentHeader: "PAYMENT-SIGNATURE: x402v2:aabbcc",
        };
      },
      async getRequest() {
        return {
          request: {
            id: "req-8",
            status: { PaidAndDelivered: null },
            policy_decision: { AutoApprove: null },
            policy_explain: {
              decision: { AutoApprove: null },
              evaluated_policies: [],
              failed_conditions: [],
              matched_rules: [],
              reason_code: "AUTO",
            },
            terminal_block_number: [],
            explanation: "x402 terminal",
            created_at_ns: 1n,
            updated_at_ns: 2n,
            wallet_id: "wallet-1",
            tx_hash: [],
            dedup_key: [],
          },
          audit_events_total: 0n,
          audit_events: [],
        };
      },
      async submitX402PaymentResult(input) {
        callbackCalls.push(input);
        return "PaidAndDelivered";
      },
      async pollForApproval() {
        return "Approved";
      },
    },
    fetchFn: async (url, init) => {
      if (!init || init.headers === undefined) {
        return {
          status: 402,
          ok: false,
          headers: new Headers({
            "Payment-Required": toB64("{}"),
          }),
        };
      }

      return {
        status: 200,
        ok: true,
        headers: new Headers({ "Payment-Response": "ok" }),
        text: async () => "paid",
      };
    },
    defaultFacilitatorUrl: "https://facilitator",
  });

  const result = await engine.fetchWithPayment("wallet-1", "https://api.example.com/resource");

  assert.equal(result.status, 200);
  assert.equal(callbackCalls.length, 0);
});

test("fetchWithPayment blocks callback retry when request has non-resumable state", async () => {
  const callbackCalls = [];

  const engine = new X402PaymentEngine({
    canisterClient: {
      async submitX402PaymentRequest() {
        return {
          requestId: "req-9",
          status: "Approved",
          policyDecision: "AutoApprove",
          policyExplain: {
            decision: "AutoApprove",
            evaluatedPolicies: [],
            failedConditions: [],
            matchedRules: [],
            reasonCode: "AUTO",
          },
        };
      },
      async buildX402PaymentHeader() {
        return {
          requestId: "req-9",
          status: "SubmittedWithPaymentHeader",
          paymentHeader: "PAYMENT-SIGNATURE: x402v2:aabbcc",
        };
      },
      async getRequest() {
        return {
          request: {
            id: "req-9",
            status: { Approved: null },
            policy_decision: { AutoApprove: null },
            policy_explain: {
              decision: { AutoApprove: null },
              evaluated_policies: [],
              failed_conditions: [],
              matched_rules: [],
              reason_code: "AUTO",
            },
            terminal_block_number: [],
            explanation: "x402 in-flight",
            created_at_ns: 1n,
            updated_at_ns: 2n,
            wallet_id: "wallet-1",
            tx_hash: [],
            dedup_key: [],
          },
          audit_events_total: 0n,
          audit_events: [],
        };
      },
      async submitX402PaymentResult(input) {
        callbackCalls.push(input);
        return "PaidAndDelivered";
      },
      async pollForApproval() {
        return "Approved";
      },
    },
    fetchFn: async (url, init) => {
      if (!init || init.headers === undefined) {
        return {
          status: 402,
          ok: false,
          headers: new Headers({
            "Payment-Required": toB64("{}"),
          }),
        };
      }

      return {
        status: 200,
        ok: true,
        headers: new Headers({ "Payment-Response": "ok" }),
        text: async () => "paid",
      };
    },
    defaultFacilitatorUrl: "https://facilitator",
  });

  await assert.rejects(
    () =>
      engine.fetchWithPayment("wallet-1", "https://api.example.com/resource"),
    (error) =>
      error instanceof PaymentFailedError
      && error.reasonCode === "state_ambiguous_retry_blocked",
  );

  assert.equal(callbackCalls.length, 0);
});

test("fetchWithPayment uses default facilitator when challenge has none and no override is set", async () => {
  const submitted = [];
  const engine = new X402PaymentEngine({
    canisterClient: {
      async submitX402PaymentRequest(input) {
        submitted.push(input);
        return {
          requestId: "req-11",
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
      async buildX402PaymentHeader() {
        return {
          requestId: "req-11",
          status: "SubmittedWithPaymentHeader",
          paymentHeader: "PAYMENT-SIGNATURE: x402v2:aabbcc",
        };
      },
      async submitX402PaymentResult() {
        return "PaidAndDelivered";
      },
      async pollForApproval() {
        return "Approved";
      },
    },
    fetchFn: async () => ({
      status: 402,
      ok: false,
      headers: new Headers({ "Payment-Required": toB64("{}") }),
    }),
    defaultFacilitatorUrl: "https://facilitator.default",
  });

  let secondCall = false;
  engine.fetchFn = async () => {
    if (!secondCall) {
      secondCall = true;
      return {
        status: 402,
        ok: false,
        headers: new Headers({ "Payment-Required": toB64("{}") }),
      };
    }

    return {
      status: 200,
      ok: true,
      headers: new Headers({ "X-Payment-Response": "ok" }),
      text: async () => "ok",
    };
  };

  const result = await engine.fetchWithPayment(
    "wallet-11",
    "https://api.example.com/resource",
    undefined,
    { facilitatorUrl: undefined },
  );

  assert.equal(result.status, 200);
  assert.equal(submitted.length, 1);
  assert.equal(submitted[0].facilitatorUrl, "https://facilitator.default");
});

test("fetchWithPayment rejects untrusted facilitator override when challenge is absent", async () => {
  const engine = new X402PaymentEngine({
    canisterClient: {
      async pollForApproval() {
        return "Approved";
      },
      async submitX402PaymentRequest() {
        throw new Error("submit should not be reached with rejected facilitator");
      },
    },
    fetchFn: async () => ({
      status: 402,
      ok: false,
      headers: new Headers({ "Payment-Required": toB64("{}") }),
    }),
    defaultFacilitatorUrl: "https://facilitator.default",
    allowedFacilitatorUrls: ["https://facilitator.allowed"],
  });

  await assert.rejects(
    () =>
      engine.fetchWithPayment("wallet-1", "https://api.example.com/resource", undefined, {
        facilitatorUrl: "https://facilitator.untrusted",
      }),
    (error) =>
      error instanceof PaymentFailedError
      && error.reasonCode === "x402_facilitator_not_allowed",
  );
});
