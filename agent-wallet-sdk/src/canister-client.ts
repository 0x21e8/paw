import { CanisterError } from "./errors.js";
import { pollUntil } from "./polling.js";
import type {
  AgentWalletActor,
  AgentWalletRequest,
  BuildX402PaymentHeaderInput,
  BuildX402PaymentHeaderResult,
  CandidResult,
  ClaimInviteInput,
  GetRequestResult,
  PollOptions,
  PolicyDecision,
  PolicyExplain,
  RequestStatus,
  SignedPayload,
  SubmitRequestInput,
  SubmitRequestResult,
  SubmitTxFinalityInput,
  SubmitX402PaymentRequestInput,
  SubmitX402PaymentResultInput,
  TxFinalityStatus,
  WalletInfo,
} from "./types.js";

function variantTag(value: unknown): string {
  if (!value || typeof value !== "object") {
    throw new Error("Expected variant object");
  }

  const withKind = value as { __kind__?: string };
  if (typeof withKind.__kind__ === "string") {
    return withKind.__kind__;
  }

  const keys = Object.keys(value as Record<string, unknown>);
  if (keys.length === 0) {
    throw new Error("Expected non-empty variant object");
  }

  return keys[0];
}

function normalizeOpt<T>(value: unknown): T | undefined {
  if (value === null || value === undefined) {
    return undefined;
  }

  if (Array.isArray(value)) {
    return value.length === 0 ? undefined : (value[0] as T);
  }

  return value as T;
}

function toOpt<T>(value: T | undefined): [] | [T] {
  return value === undefined ? [] : [value];
}

function toVariant<TTag extends string>(tag: TTag): Record<TTag, null> {
  return { [tag]: null } as Record<TTag, null>;
}

function unwrapResult<T>(result: CandidResult<T>): T {
  const tag = variantTag(result);
  if (tag === "Ok") {
    return (result as { Ok: T }).Ok;
  }

  const err = (result as { Err?: { reason_code?: string; message?: string } }).Err;
  throw new CanisterError(err?.reason_code ?? "UNKNOWN", err?.message ?? "Unknown canister error");
}

function normalizePolicyExplain(explain: {
  decision: unknown;
  evaluated_policies: string[];
  failed_conditions: string[];
  matched_rules: string[];
  reason_code: string;
}): PolicyExplain {
  return {
    decision: variantTag(explain.decision) as PolicyDecision,
    evaluatedPolicies: explain.evaluated_policies,
    failedConditions: explain.failed_conditions,
    matchedRules: explain.matched_rules,
    reasonCode: explain.reason_code,
  };
}

function normalizeSubmitRequestResult(raw: {
  request_id: string;
  status: unknown;
  policy_decision: unknown;
  policy_explain: {
    decision: unknown;
    evaluated_policies: string[];
    failed_conditions: string[];
    matched_rules: string[];
    reason_code: string;
  };
}): SubmitRequestResult {
  return {
    requestId: raw.request_id,
    status: variantTag(raw.status) as RequestStatus,
    policyDecision: variantTag(raw.policy_decision) as PolicyDecision,
    policyExplain: normalizePolicyExplain(raw.policy_explain),
  };
}

function normalizeWalletRequest(raw: {
  id: string;
  status: unknown;
  policy_decision: unknown;
  policy_explain: {
    decision: unknown;
    evaluated_policies: string[];
    failed_conditions: string[];
    matched_rules: string[];
    reason_code: string;
  };
  terminal_block_number: [] | [bigint];
  explanation: string;
  created_at_ns: bigint;
  updated_at_ns: bigint;
  wallet_id: string;
  tx_hash: [] | [string];
  dedup_key: [] | [string];
}): AgentWalletRequest {
  return {
    id: raw.id,
    status: variantTag(raw.status) as RequestStatus,
    policyDecision: variantTag(raw.policy_decision) as PolicyDecision,
    policyExplain: normalizePolicyExplain(raw.policy_explain),
    terminalBlockNumber: normalizeOpt<bigint>(raw.terminal_block_number),
    explanation: raw.explanation,
    createdAtNs: raw.created_at_ns,
    updatedAtNs: raw.updated_at_ns,
    walletId: raw.wallet_id,
    txHash: normalizeOpt<string>(raw.tx_hash),
    dedupKey: normalizeOpt<string>(raw.dedup_key),
  };
}

function txFinalityVariant(status: TxFinalityStatus):
  | { Failed: null }
  | { Confirmed: null }
  | { Cancelled: null } {
  if (status === "Failed") {
    return toVariant("Failed");
  }
  if (status === "Cancelled") {
    return toVariant("Cancelled");
  }

  return toVariant("Confirmed");
}

function paymentResultVariant(result: "PaymentFailed" | "PaidAndDelivered"):
  | { PaymentFailed: null }
  | { PaidAndDelivered: null } {
  if (result === "PaymentFailed") {
    return toVariant("PaymentFailed");
  }

  return toVariant("PaidAndDelivered");
}

function failureSourceVariant(source: "Facilitator" | "ProtectedResource"):
  | { Facilitator: null }
  | { ProtectedResource: null } {
  if (source === "Facilitator") {
    return toVariant("Facilitator");
  }

  return toVariant("ProtectedResource");
}

export class AgentWalletCanisterClient {
  private readonly actor: AgentWalletActor;

  constructor(input: { actor: AgentWalletActor }) {
    this.actor = input.actor;
  }

  async claimInvite(input: ClaimInviteInput): Promise<void> {
    await unwrapResult(
      await this.actor.claim_agent_invite({
        invite_id: input.inviteId,
        invite_secret: input.inviteSecret,
        label_override: toOpt(input.labelOverride),
      }),
    );
  }

  async getWalletInfo(): Promise<WalletInfo> {
    const wallets = await this.actor.list_my_wallets([]);
    if (wallets.items.length === 0) {
      throw new CanisterError("WALLET_NOT_FOUND", "No wallet associated with this principal");
    }

    const wallet = wallets.items[0];
    const principalRaw = normalizeOpt<unknown>(wallet.agent_principal);
    const principal =
      principalRaw && typeof (principalRaw as { toText?: () => string }).toText === "function"
        ? (principalRaw as { toText: () => string }).toText()
        : String(principalRaw ?? "");

    return {
      principal,
      walletId: wallet.wallet_id,
      evmAddress: wallet.evm_address,
    };
  }

  async submitRequest(input: SubmitRequestInput): Promise<SubmitRequestResult> {
    const evmIntent =
      input.intent.evm.kind === "Transfer"
        ? {
            Transfer: {
              to: input.intent.evm.to,
              token: toOpt(input.intent.evm.token),
              amount: input.intent.evm.amount,
            },
          }
        : input.intent.evm.kind === "Approve"
          ? {
              Approve: {
                token: input.intent.evm.token,
                spender: input.intent.evm.spender,
                amount: input.intent.evm.amount,
              },
            }
          : {
              ContractCall: {
                to: input.intent.evm.to,
                calldata: input.intent.evm.calldata,
                value: toOpt(input.intent.evm.value),
              },
            };

    const raw = unwrapResult(
      await this.actor.submit_agent_wallet_request({
        wallet_id: input.walletId,
        explanation: input.explanation,
        dedup_key: toOpt(input.dedupKey),
        intent: {
          method: input.intent.method,
          chain_id: BigInt(input.intent.chainId),
          evm: evmIntent,
        },
      }),
    );

    return normalizeSubmitRequestResult(raw);
  }

  async submitX402PaymentRequest(input: SubmitX402PaymentRequestInput): Promise<SubmitRequestResult> {
    const raw = unwrapResult(
      await this.actor.submit_x402_payment_request({
        wallet_id: input.walletId,
        explanation: input.explanation,
        payment_required_header: input.paymentRequiredHeader,
        resource_origin: input.resourceOrigin,
        facilitator_url: input.facilitatorUrl,
        dedup_key: toOpt(input.dedupKey),
      }),
    );

    return normalizeSubmitRequestResult(raw);
  }

  async buildX402PaymentHeader(input: BuildX402PaymentHeaderInput): Promise<BuildX402PaymentHeaderResult> {
    const raw = unwrapResult(
      await this.actor.build_x402_payment_header({
        request_id: input.requestId,
        nonce: input.nonce,
        facilitator_url: input.facilitatorUrl,
        supported_capabilities: input.supportedCapabilities,
      }),
    );

    return {
      requestId: raw.request_id,
      status: variantTag(raw.status) as RequestStatus,
      paymentHeader: raw.payment_header,
    };
  }

  async getRequest(requestId: string): Promise<GetRequestResult> {
    const raw = unwrapResult(await this.actor.get_request(requestId, []));

    return {
      request: normalizeWalletRequest(raw.request),
      auditEventsTotal: raw.audit_events_total,
      auditEvents: raw.audit_events,
    };
  }

  async getSignedPayload(requestId: string): Promise<SignedPayload> {
    const raw = unwrapResult(await this.actor.get_signed_payload(requestId));
    return {
      canonicalPayload: raw.signed_payload.canonical_payload,
      signatureHex: raw.signed_payload.signature_hex,
    };
  }

  async submitTxHashCallback(requestId: string, txHash: string): Promise<RequestStatus> {
    return variantTag(
      unwrapResult(
        await this.actor.submit_tx_hash_callback({
          request_id: requestId,
          tx_hash: txHash,
        }),
      ),
    ) as RequestStatus;
  }

  async submitTxFinalityCallback(input: SubmitTxFinalityInput): Promise<RequestStatus> {
    return variantTag(
      unwrapResult(
        await this.actor.submit_tx_finality_callback({
          request_id: input.requestId,
          status: txFinalityVariant(input.status),
          block_number: toOpt(input.blockNumber),
          reason: toOpt(input.reason),
        }),
      ),
    ) as RequestStatus;
  }

  async submitX402PaymentResult(input: SubmitX402PaymentResultInput): Promise<RequestStatus> {
    return variantTag(
      unwrapResult(
        await this.actor.submit_x402_payment_result({
          request_id: input.requestId,
          submission_id: input.submissionId,
          result: paymentResultVariant(input.result),
          failure_source: input.failureSource ? [failureSourceVariant(input.failureSource)] : [],
          failure_detail: toOpt(input.failureDetail),
          payment_response: toOpt(input.paymentResponse),
        }),
      ),
    ) as RequestStatus;
  }

  async pollForApproval(requestId: string, opts: PollOptions = {}): Promise<RequestStatus> {
    const timeoutMs = opts.timeoutMs ?? 300_000;
    const intervalMs = opts.intervalMs ?? 2_000;

    const result = await pollUntil(
      async () => {
        const request = await this.getRequest(requestId);
        return request.request.status;
      },
      (status) => status !== "PendingApproval" && status !== "Created" && status !== "Processing",
      { timeoutMs, intervalMs },
    );

    return result ?? "PendingApproval";
  }
}
