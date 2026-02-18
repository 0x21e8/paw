import {
  CanisterError,
  ApprovalTimeoutError,
  PaymentFailedError,
  PolicyDeniedError,
} from "./errors.js";
import type {
  BuildX402PaymentHeaderResult,
  PaymentOptions,
  RequestStatus,
  GetRequestResult,
  SubmitRequestResult,
  X402Capability,
} from "./types.js";

function createSubmissionId(): string {
  if (typeof globalThis.crypto?.randomUUID === "function") {
    return globalThis.crypto.randomUUID();
  }

  return `${Date.now()}-${Math.random().toString(16).slice(2)}`;
}

function createDeterministicSubmissionId(seed: string): string {
  let hash = 0x811c9dc5 >>> 0;

  for (let index = 0; index < seed.length; index += 1) {
    hash ^= seed.charCodeAt(index);
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }

  return `x402-result-${hash.toString(16)}`;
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

function normalizeFacilitatorUrl(value: string): string {
  const trimmed = value.trim();
  if (!trimmed) {
    return "";
  }

  try {
    return new URL(trimmed).toString().replace(/\/+$/u, "");
  } catch {
    return trimmed.toLowerCase().replace(/\/+$/u, "");
  }
}

function readStringField(value: unknown, ...candidateKeys: string[]): string | undefined {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return undefined;
  }

  const record = value as Record<string, unknown>;

  for (const key of candidateKeys) {
    const raw = record[key];
    if (typeof raw === "string" && raw.trim()) {
      return raw;
    }
    if (typeof raw === "object" && raw !== null && "url" in raw && typeof raw.url === "string") {
      return raw.url;
    }
  }

  return undefined;
}

function readFacilitatorFromObject(value: unknown): string | undefined {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return undefined;
  }

  const record = value as Record<string, unknown>;

  return (
    readStringField(
      record,
      "facilitator",
      "facilitatorUrl",
      "facilitator_url",
      "facilitatorEndpoint",
      "facilitator_endpoint",
      "facilitatorEndpointUrl",
      "facilitator_endpoint_url",
    ) ??
    readStringField(
      record.resource,
      "facilitator",
      "facilitatorUrl",
      "facilitator_url",
      "facilitatorEndpoint",
      "facilitator_endpoint",
    ) ??
    readStringField(
      record.metadata,
      "facilitator",
      "facilitatorUrl",
      "facilitator_url",
      "facilitatorEndpoint",
      "facilitator_endpoint",
    ) ??
    (Array.isArray(record.accepts) && record.accepts.length === 1
      ? readStringField(
          record.accepts[0],
          "facilitator",
          "facilitatorUrl",
          "facilitator_url",
          "facilitatorEndpoint",
          "facilitator_endpoint",
        )
      : undefined)
  );
}

function extractFacilitatorFromChallenge(headerValue: string): string | undefined {
  if (!headerValue) {
    return undefined;
  }

  let parsed;
  try {
    parsed = JSON.parse(headerValue);
  } catch {
    return undefined;
  }

  return readFacilitatorFromObject(parsed);
}

function isFacilitatorAllowed(candidate: string, allowlist: string[]): boolean {
  if (!candidate) {
    return false;
  }

  const normalizedCandidate = normalizeFacilitatorUrl(candidate);
  if (!Array.isArray(allowlist) || allowlist.length === 0) {
    return true;
  }

  return allowlist
    .map((item) => normalizeFacilitatorUrl(item))
    .some((allowed) => allowed && allowed === normalizedCandidate);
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

function normalizeRequestStatus(value: unknown): RequestStatus | undefined {
  if (typeof value === "string") {
    return value as RequestStatus;
  }

  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return undefined;
  }

  const keys = Object.keys(value as Record<string, unknown>);
  if (keys.length !== 1) {
    return undefined;
  }

  return keys[0] as RequestStatus;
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
  getRequest?: (requestId: string) => Promise<GetRequestResult>;
}

export class X402PaymentEngine {
  private readonly canisterClient: X402PaymentEngineClient;
  private readonly fetchFn: typeof fetch;
  private readonly defaultFacilitatorUrl: string;
  private readonly approvalPollIntervalMs: number;
  private readonly defaultApprovalTimeoutMs: number;
  private readonly supportedCapabilities: X402Capability[];
  private readonly requireChallengeFacilitator: boolean;
  private readonly allowedFacilitatorUrls: string[];

  constructor(input: {
    canisterClient: X402PaymentEngineClient;
    fetchFn?: typeof fetch;
    defaultFacilitatorUrl: string;
    requireChallengeFacilitator?: boolean;
    allowedFacilitatorUrls?: string[];
    approvalPollIntervalMs?: number;
    defaultApprovalTimeoutMs?: number;
    supportedCapabilities?: X402Capability[];
  }) {
    this.canisterClient = input.canisterClient;
    this.fetchFn = input.fetchFn ?? fetch;
    this.defaultFacilitatorUrl = input.defaultFacilitatorUrl;
    this.requireChallengeFacilitator = input.requireChallengeFacilitator ?? false;
    this.allowedFacilitatorUrls = input.allowedFacilitatorUrls ?? [];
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
    const challengeFacilitatorUrl = extractFacilitatorFromChallenge(normalizedPaymentRequiredHeader);
    const challengeUrlFromRequest = challengeFacilitatorUrl ?? opts.facilitatorUrl;

    if (this.requireChallengeFacilitator && !challengeFacilitatorUrl) {
      throw new PaymentFailedError(
        "unknown",
        "ProtectedResource",
        "x402 facilitator must be provided in payment challenge metadata",
        "x402_facilitator_not_allowed",
      );
    }

    const getRequestStatus = async (
      requestId: string,
    ): Promise<RequestStatus | undefined> => {
      const fetchRequest = this.canisterClient.getRequest;
      if (typeof fetchRequest !== "function") {
        return undefined;
      }
      const state = await fetchRequest(requestId);
      return normalizeRequestStatus(state?.request?.status);
    };

    const submitCallbackWithReplaySafety = async (input: {
      requestId: string;
      submissionId: string;
      result: "PaymentFailed" | "PaidAndDelivered";
      failureSource?: "Facilitator" | "ProtectedResource";
      failureDetail?: string;
      paymentResponse?: string;
    }) => {
      try {
        return await this.canisterClient.submitX402PaymentResult(input);
      } catch (error) {
        if (!(error instanceof CanisterError) || error.reasonCode !== "x402_result_replay") {
          throw error;
        }

        const replayState = await getRequestStatus(input.requestId);
        if (replayState === "PaidAndDelivered" || replayState === "PaymentFailed") {
          return replayState;
        }

        throw new PaymentFailedError(
          input.requestId,
          input.failureSource,
          `x402 request ${input.requestId} is in ambiguous callback state ${replayState ?? "unknown"}`,
          "state_ambiguous_retry_blocked",
        );
      }
    };

    const facilitatorUrl = (() => {
      if (!challengeUrlFromRequest) {
        return this.defaultFacilitatorUrl;
      }

      if (!isFacilitatorAllowed(challengeUrlFromRequest, this.allowedFacilitatorUrls)) {
        throw new PaymentFailedError(
          "unknown",
          "Facilitator",
          `Facilitator ${challengeUrlFromRequest} is not allowed for x402 challenge payment`,
          "x402_facilitator_not_allowed",
        );
      }

      return challengeUrlFromRequest;
    })();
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
      const submissionId = createDeterministicSubmissionId(
        `${submitted.requestId}:${builtHeader.paymentHeader}:invalid-header`,
      );

      await this.canisterClient.submitX402PaymentResult({
        requestId: submitted.requestId,
        submissionId,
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
    const preCallbackStatus = await getRequestStatus(submitted.requestId);
    if (preCallbackStatus === "PaidAndDelivered" || preCallbackStatus === "PaymentFailed") {
      if (!paidResponse.ok || preCallbackStatus === "PaymentFailed") {
        throw new PaymentFailedError(
          submitted.requestId,
          "ProtectedResource",
          `x402 request ${submitted.requestId} is in terminal state ${preCallbackStatus}`,
          "state_ambiguous_retry_blocked",
        );
      }

      return paidResponse;
    }

    if (
      preCallbackStatus !== undefined &&
      preCallbackStatus !== "SignedPaymentPayload" &&
      preCallbackStatus !== "SubmittedWithPaymentHeader"
    ) {
      throw new PaymentFailedError(
        submitted.requestId,
        "ProtectedResource",
        `x402 request ${submitted.requestId} is in invalid callback state ${preCallbackStatus}`,
        "state_ambiguous_retry_blocked",
      );
    }

    const callbackSubmissionId = createDeterministicSubmissionId(
      `${submitted.requestId}:${builtHeader.paymentHeader}:${paidResponse.status}`,
    );
    const callbackStatus = await submitCallbackWithReplaySafety({
      requestId: submitted.requestId,
      submissionId: callbackSubmissionId,
      result: paidResponse.ok ? "PaidAndDelivered" : "PaymentFailed",
      failureSource: paidResponse.ok ? undefined : "ProtectedResource",
      failureDetail: paidResponse.ok ? undefined : `HTTP ${paidResponse.status}`,
      paymentResponse,
    });

    if (!paidResponse.ok || callbackStatus !== "PaidAndDelivered") {
      const failureDetail = paidResponse.ok
        ? `x402 callback ended in state ${callbackStatus}`
        : `HTTP ${paidResponse.status}`;

      throw new PaymentFailedError(submitted.requestId, "ProtectedResource", failureDetail);
    }

    return paidResponse;
  }
}
