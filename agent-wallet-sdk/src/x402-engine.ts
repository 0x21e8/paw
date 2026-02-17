import {
  ApprovalTimeoutError,
  PaymentFailedError,
  PolicyDeniedError,
} from "./errors.js";
import type {
  BuildX402PaymentHeaderResult,
  PaymentOptions,
  RequestStatus,
  SubmitRequestResult,
  X402Capability,
} from "./types.js";

function createSubmissionId(): string {
  if (typeof globalThis.crypto?.randomUUID === "function") {
    return globalThis.crypto.randomUUID();
  }

  return `${Date.now()}-${Math.random().toString(16).slice(2)}`;
}

function normalizePaymentRequiredHeader(rawHeader: string): string {
  if (!rawHeader) {
    return rawHeader;
  }

  try {
    return Buffer.from(rawHeader, "base64").toString("utf8");
  } catch {
    return rawHeader;
  }
}

function getPaymentRequiredHeader(response: { headers: Headers }): string | undefined {
  return (
    response.headers.get("Payment-Required") ??
    response.headers.get("PAYMENT-REQUIRED") ??
    undefined
  );
}

function getPaymentResponseHeader(response: { headers: Headers }): string | undefined {
  return (
    response.headers.get("Payment-Response") ??
    response.headers.get("X-Payment-Response") ??
    undefined
  );
}

function canonicalPaymentHeaderFailureReason(paymentHeader: string): string | undefined {
  const prefix = "PAYMENT-SIGNATURE: x402v2:";
  if (!paymentHeader.startsWith(prefix)) {
    return "invalid canister payment header format: expected PAYMENT-SIGNATURE: x402v2:<hex>";
  }

  const signatureHex = paymentHeader.slice(prefix.length);
  if (!signatureHex || !/^[0-9a-fA-F]+$/.test(signatureHex)) {
    return "invalid canister payment header format: expected PAYMENT-SIGNATURE: x402v2:<hex>";
  }

  return undefined;
}

export interface X402PaymentEngineClient {
  submitX402PaymentRequest(input: {
    walletId: string;
    explanation: string;
    paymentRequiredHeader: string;
    resourceOrigin: string;
    facilitatorUrl: string;
    dedupKey?: string;
  }): Promise<SubmitRequestResult>;
  buildX402PaymentHeader(input: {
    requestId: string;
    nonce: string;
    facilitatorUrl: string;
    supportedCapabilities: X402Capability[];
  }): Promise<BuildX402PaymentHeaderResult>;
  pollForApproval(requestId: string, opts?: { timeoutMs?: number; intervalMs?: number }): Promise<RequestStatus>;
  submitX402PaymentResult(input: {
    requestId: string;
    submissionId: string;
    result: "PaymentFailed" | "PaidAndDelivered";
    failureSource?: "Facilitator" | "ProtectedResource";
    failureDetail?: string;
    paymentResponse?: string;
  }): Promise<RequestStatus>;
}

export class X402PaymentEngine {
  private readonly canisterClient: X402PaymentEngineClient;
  private readonly fetchFn: typeof fetch;
  private readonly defaultFacilitatorUrl: string;
  private readonly approvalPollIntervalMs: number;
  private readonly defaultApprovalTimeoutMs: number;
  private readonly supportedCapabilities: X402Capability[];

  constructor(input: {
    canisterClient: X402PaymentEngineClient;
    fetchFn?: typeof fetch;
    defaultFacilitatorUrl: string;
    approvalPollIntervalMs?: number;
    defaultApprovalTimeoutMs?: number;
    supportedCapabilities?: X402Capability[];
  }) {
    this.canisterClient = input.canisterClient;
    this.fetchFn = input.fetchFn ?? fetch;
    this.defaultFacilitatorUrl = input.defaultFacilitatorUrl;
    this.approvalPollIntervalMs = input.approvalPollIntervalMs ?? 2_000;
    this.defaultApprovalTimeoutMs = input.defaultApprovalTimeoutMs ?? 300_000;
    this.supportedCapabilities = input.supportedCapabilities ?? [
      { scheme: "exact", network: "eip155:8453" },
      { scheme: "exact", network: "eip155:84532" },
    ];
  }

  async fetchWithPayment(
    walletId: string,
    url: string | URL,
    init?: RequestInit,
    opts: PaymentOptions = {},
  ): Promise<Response> {
    const firstResponse = await this.fetchFn(url, init);
    if (firstResponse.status !== 402) {
      return firstResponse;
    }

    const paymentRequiredHeader = getPaymentRequiredHeader(firstResponse);
    if (!paymentRequiredHeader) {
      throw new PaymentFailedError("unknown", "ProtectedResource", "402 missing Payment-Required header");
    }

    const normalizedPaymentRequiredHeader = normalizePaymentRequiredHeader(paymentRequiredHeader);
    const targetUrl = new URL(url);
    const facilitatorUrl = opts.facilitatorUrl ?? this.defaultFacilitatorUrl;
    const explanation = opts.explanation ?? `x402 payment for ${targetUrl.toString()}`;

    const submitted = await this.canisterClient.submitX402PaymentRequest({
      walletId,
      explanation,
      dedupKey: opts.dedupKey,
      paymentRequiredHeader: normalizedPaymentRequiredHeader,
      resourceOrigin: targetUrl.origin,
      facilitatorUrl,
    });

    if (submitted.policyDecision === "Deny") {
      throw new PolicyDeniedError(submitted.policyDecision, submitted.policyExplain);
    }

    if (submitted.policyDecision === "Escalate" || submitted.status === "PendingApproval") {
      const status = await this.canisterClient.pollForApproval(submitted.requestId, {
        timeoutMs: opts.approvalTimeoutMs ?? this.defaultApprovalTimeoutMs,
        intervalMs: this.approvalPollIntervalMs,
      });

      if (status === "PendingApproval") {
        throw new ApprovalTimeoutError(submitted.requestId);
      }

      if (status === "Rejected") {
        throw new PolicyDeniedError("Deny", submitted.policyExplain);
      }
    }

    const nonce = createSubmissionId();
    const builtHeader = await this.canisterClient.buildX402PaymentHeader({
      requestId: submitted.requestId,
      nonce,
      facilitatorUrl,
      supportedCapabilities: this.supportedCapabilities,
    });
    const invalidPaymentHeader = canonicalPaymentHeaderFailureReason(builtHeader.paymentHeader);
    if (invalidPaymentHeader) {
      await this.canisterClient.submitX402PaymentResult({
        requestId: submitted.requestId,
        submissionId: createSubmissionId(),
        result: "PaymentFailed",
        failureSource: "Facilitator",
        failureDetail: invalidPaymentHeader,
      });
      throw new PaymentFailedError(submitted.requestId, "Facilitator", invalidPaymentHeader);
    }

    const retryHeaders = new Headers(init?.headers);
    retryHeaders.set("Payment-Signature", builtHeader.paymentHeader);

    const paidResponse = await this.fetchFn(url, {
      ...init,
      headers: retryHeaders,
    });

    const paymentResponse = getPaymentResponseHeader(paidResponse);

    await this.canisterClient.submitX402PaymentResult({
      requestId: submitted.requestId,
      submissionId: createSubmissionId(),
      result: paidResponse.ok ? "PaidAndDelivered" : "PaymentFailed",
      failureSource: paidResponse.ok ? undefined : "ProtectedResource",
      failureDetail: paidResponse.ok ? undefined : `HTTP ${paidResponse.status}`,
      paymentResponse,
    });

    if (!paidResponse.ok) {
      throw new PaymentFailedError(submitted.requestId, "ProtectedResource", `HTTP ${paidResponse.status}`);
    }

    return paidResponse;
  }
}
