import type { PolicyDecision, PolicyExplain } from "./types.js";

export class AgentWalletError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "AgentWalletError";
  }
}

export class PolicyDeniedError extends AgentWalletError {
  readonly decision: PolicyDecision;
  readonly explain: PolicyExplain;

  constructor(decision: PolicyDecision, explain: PolicyExplain) {
    super(`Policy denied request (${explain.reasonCode})`);
    this.name = "PolicyDeniedError";
    this.decision = decision;
    this.explain = explain;
  }
}

export class ApprovalTimeoutError extends AgentWalletError {
  readonly requestId: string;

  constructor(requestId: string) {
    super(`Timed out waiting for request approval: ${requestId}`);
    this.name = "ApprovalTimeoutError";
    this.requestId = requestId;
  }
}

export class PaymentFailedError extends AgentWalletError {
  readonly requestId: string;
  readonly reasonCode?: string;
  readonly failureSource?: "Facilitator" | "ProtectedResource";
  readonly failureDetail?: string;

  constructor(
    requestId: string,
    failureSource?: "Facilitator" | "ProtectedResource",
    failureDetail?: string,
    reasonCode?: string,
  ) {
    super(`x402 payment failed for request ${requestId}${failureDetail ? `: ${failureDetail}` : ""}`);
    this.name = "PaymentFailedError";
    this.requestId = requestId;
    this.failureSource = failureSource;
    this.failureDetail = failureDetail;
    this.reasonCode = reasonCode;
  }
}

export class CanisterError extends AgentWalletError {
  readonly reasonCode: string;

  constructor(reasonCode: string, message: string) {
    super(`Canister error (${reasonCode}): ${message}`);
    this.name = "CanisterError";
    this.reasonCode = reasonCode;
  }
}
