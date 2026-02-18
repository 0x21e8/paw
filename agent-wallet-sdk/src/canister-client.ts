import { CanisterError } from "./errors.js";
import { pollUntil } from "./polling.js";
import type {
  AgentWalletActor,
  AgentWalletRequest,
  AggregationFilter,
  AggregationRule,
  BuildSignedEvmTransactionInput,
  BuildSignedEvmTransactionResult,
  BuildX402PaymentHeaderInput,
  BuildX402PaymentHeaderResult,
  CandidResult,
  ChainType,
  ClaimInviteInput,
  ConditionOperator,
  ConditionSet,
  ConditionValue,
  CreatePolicyInput,
  CreatePolicyResult,
  FieldSource,
  GetRequestResult,
  ListPoliciesResult,
  ListPolicyChangeRequestsResult,
  ListPolicyVersionsResult,
  ListWalletRequestsResult,
  PaginationOptions,
  PollOptions,
  PolicyAction,
  PolicyChangeRequestRecord,
  PolicyChangeStatus,
  PolicyDecision,
  PolicyExplain,
  PolicyHead,
  PolicyLifecycleStatus,
  PolicySpec,
  PolicyVersionRecord,
  RequestStatus,
  SetWalletPolicyBindingInput,
  SimulatePolicyDecisionInput,
  SubmitPolicyChangeInput,
  SubmitRequestInput,
  SubmitRequestResult,
  SubmitTxFinalityInput,
  SubmitX402PaymentRequestInput,
  SubmitX402PaymentResultInput,
  TxFinalityStatus,
  WalletInfo,
  WalletPolicyBinding,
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

function normalizeRequestStatus(value: unknown): RequestStatus {
  if (typeof value === "string") {
    return value as RequestStatus;
  }

  return variantTag(value) as RequestStatus;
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

function policyActionVariant(action: PolicyAction): { Allow: null } | { Deny: null } {
  return action === "Allow" ? toVariant("Allow") : toVariant("Deny");
}

function chainTypeVariant(chainType: ChainType): { Evm: null } {
  if (chainType !== "Evm") {
    throw new Error(`Unsupported chain type: ${chainType}`);
  }
  return toVariant("Evm");
}

function fieldSourceVariant(
  fieldSource: FieldSource,
): { Tx: null } | { X402: null } | { System: null } | { Aggregation: null } {
  return toVariant(fieldSource);
}

function conditionOperatorVariant(
  operator: ConditionOperator,
): { Eq: null } | { In: null } | { NotIn: null } | { Lte: null } | { Gte: null } {
  return toVariant(operator);
}

function conditionValueToCandid(
  value: ConditionValue,
): { Text: string } | { Nat: bigint } | { TextList: string[] } | { ConditionSetRef: string } {
  if (value.kind === "Text") {
    return { Text: value.value };
  }
  if (value.kind === "Nat") {
    return { Nat: value.value };
  }
  if (value.kind === "TextList") {
    return { TextList: value.value };
  }

  return { ConditionSetRef: value.value };
}

function conditionValueFromCandid(value: unknown): ConditionValue {
  const tag = variantTag(value);
  const raw = value as {
    Text?: string;
    Nat?: bigint;
    TextList?: string[];
    ConditionSetRef?: string;
  };

  if (tag === "Text") {
    return { kind: "Text", value: raw.Text ?? "" };
  }
  if (tag === "Nat") {
    return { kind: "Nat", value: raw.Nat ?? 0n };
  }
  if (tag === "TextList") {
    return { kind: "TextList", value: raw.TextList ?? [] };
  }

  return { kind: "ConditionSetRef", value: raw.ConditionSetRef ?? "" };
}

function policySpecToCandid(spec: PolicySpec): {
  rules: Array<{
    id: string;
    method: string;
    action: { Allow: null } | { Deny: null };
    require_approval: boolean;
    conditions: Array<{
      field_source: { Tx: null } | { X402: null } | { System: null } | { Aggregation: null };
      field: string;
      operator: { Eq: null } | { In: null } | { NotIn: null } | { Lte: null } | { Gte: null };
      value: { Text: string } | { Nat: bigint } | { TextList: string[] } | { ConditionSetRef: string };
    }>;
  }>;
  condition_sets: Array<{ id: string; values: string[] }>;
  aggregations: Array<{
    id: string;
    metric: string;
    window_seconds: bigint;
    group_by: string[];
    filters: Array<{
      field: string;
      op: { Eq: null } | { In: null } | { NotIn: null } | { Lte: null } | { Gte: null };
      value: { Text: string } | { Nat: bigint } | { TextList: string[] } | { ConditionSetRef: string };
    }>;
    limit: bigint;
  }>;
} {
  return {
    rules: spec.rules.map((rule) => ({
      id: rule.id,
      method: rule.method,
      action: policyActionVariant(rule.action),
      require_approval: rule.requireApproval,
      conditions: rule.conditions.map((condition) => ({
        field_source: fieldSourceVariant(condition.fieldSource),
        field: condition.field,
        operator: conditionOperatorVariant(condition.operator),
        value: conditionValueToCandid(condition.value),
      })),
    })),
    condition_sets: spec.conditionSets.map((set) => ({
      id: set.id,
      values: set.values,
    })),
    aggregations: spec.aggregations.map((aggregation) => ({
      id: aggregation.id,
      metric: aggregation.metric,
      window_seconds: aggregation.windowSeconds,
      group_by: aggregation.groupBy,
      filters: aggregation.filters.map((filter) => ({
        field: filter.field,
        op: conditionOperatorVariant(filter.op),
        value: conditionValueToCandid(filter.value),
      })),
      limit: aggregation.limit,
    })),
  };
}

function normalizePolicySpec(raw: {
  rules: Array<{
    id: string;
    method: string;
    action: unknown;
    require_approval: boolean;
    conditions: Array<{
      field_source: unknown;
      field: string;
      operator: unknown;
      value: unknown;
    }>;
  }>;
  condition_sets: Array<{ id: string; values: string[] }>;
  aggregations: Array<{
    id: string;
    metric: string;
    window_seconds: bigint;
    group_by: string[];
    filters: Array<{ field: string; op: unknown; value: unknown }>;
    limit: bigint;
  }>;
}): PolicySpec {
  return {
    rules: raw.rules.map((rule) => ({
      id: rule.id,
      method: rule.method,
      action: variantTag(rule.action) as PolicyAction,
      requireApproval: rule.require_approval,
      conditions: rule.conditions.map((condition) => ({
        fieldSource: variantTag(condition.field_source) as FieldSource,
        field: condition.field,
        operator: variantTag(condition.operator) as ConditionOperator,
        value: conditionValueFromCandid(condition.value),
      })),
    })),
    conditionSets: raw.condition_sets.map((set): ConditionSet => ({
      id: set.id,
      values: set.values,
    })),
    aggregations: raw.aggregations.map((aggregation): AggregationRule => ({
      id: aggregation.id,
      metric: aggregation.metric,
      windowSeconds: aggregation.window_seconds,
      groupBy: aggregation.group_by,
      filters: aggregation.filters.map((filter): AggregationFilter => ({
        field: filter.field,
        op: variantTag(filter.op) as ConditionOperator,
        value: conditionValueFromCandid(filter.value),
      })),
      limit: aggregation.limit,
    })),
  };
}

function normalizePolicyHead(raw: {
  policy_id: string;
  owner_id: unknown;
  created_by: unknown;
  created_by_delegated_agent: boolean;
  chain_type: unknown;
  status: unknown;
  active_version: bigint;
  created_at_ns: bigint;
  updated_at_ns: bigint;
}): PolicyHead {
  return {
    policyId: raw.policy_id,
    ownerId: raw.owner_id,
    createdBy: raw.created_by,
    createdByDelegatedAgent: raw.created_by_delegated_agent,
    chainType: variantTag(raw.chain_type) as ChainType,
    status: variantTag(raw.status) as PolicyLifecycleStatus,
    activeVersion: raw.active_version,
    createdAtNs: raw.created_at_ns,
    updatedAtNs: raw.updated_at_ns,
  };
}

function normalizePolicyVersionRecord(raw: {
  policy_id: string;
  version: bigint;
  spec: {
    rules: Array<{
      id: string;
      method: string;
      action: unknown;
      require_approval: boolean;
      conditions: Array<{
        field_source: unknown;
        field: string;
        operator: unknown;
        value: unknown;
      }>;
    }>;
    condition_sets: Array<{ id: string; values: string[] }>;
    aggregations: Array<{
      id: string;
      metric: string;
      window_seconds: bigint;
      group_by: string[];
      filters: Array<{ field: string; op: unknown; value: unknown }>;
      limit: bigint;
    }>;
  };
  created_by: unknown;
  created_by_delegated_agent: boolean;
  created_at_ns: bigint;
}): PolicyVersionRecord {
  return {
    policyId: raw.policy_id,
    version: raw.version,
    spec: normalizePolicySpec(raw.spec),
    createdBy: raw.created_by,
    createdByDelegatedAgent: raw.created_by_delegated_agent,
    createdAtNs: raw.created_at_ns,
  };
}

function normalizePolicyChangeRecord(raw: {
  change_id: string;
  policy_id: string;
  base_version: bigint;
  proposed_spec: {
    rules: Array<{
      id: string;
      method: string;
      action: unknown;
      require_approval: boolean;
      conditions: Array<{
        field_source: unknown;
        field: string;
        operator: unknown;
        value: unknown;
      }>;
    }>;
    condition_sets: Array<{ id: string; values: string[] }>;
    aggregations: Array<{
      id: string;
      metric: string;
      window_seconds: bigint;
      group_by: string[];
      filters: Array<{ field: string; op: unknown; value: unknown }>;
      limit: bigint;
    }>;
  };
  explanation: string;
  proposed_by: unknown;
  status: unknown;
  decided_by: [] | [unknown];
  created_at_ns: bigint;
  decided_at_ns: [] | [bigint];
}): PolicyChangeRequestRecord {
  return {
    changeId: raw.change_id,
    policyId: raw.policy_id,
    baseVersion: raw.base_version,
    proposedSpec: normalizePolicySpec(raw.proposed_spec),
    explanation: raw.explanation,
    proposedBy: raw.proposed_by,
    status: variantTag(raw.status) as PolicyChangeStatus,
    decidedBy: normalizeOpt(raw.decided_by),
    createdAtNs: raw.created_at_ns,
    decidedAtNs: normalizeOpt(raw.decided_at_ns),
  };
}

function normalizeWalletPolicyBinding(raw: {
  wallet_id: string;
  policy_ids: string[];
  updated_at_ns: bigint;
}): WalletPolicyBinding {
  return {
    walletId: raw.wallet_id,
    policyIds: raw.policy_ids,
    updatedAtNs: raw.updated_at_ns,
  };
}

function toCandidIntent(input: SubmitRequestInput["intent"]): {
  method: string;
  chain_id: bigint;
  evm:
    | { Transfer: { to: string; token: [] | [string]; amount: string } }
    | { Approve: { token: string; spender: string; amount: string } }
    | { ContractCall: { to: string; calldata: string; value: [] | [string] } };
} {
  const evmIntent =
    input.evm.kind === "Transfer"
      ? {
          Transfer: {
            to: input.evm.to,
            token: toOpt(input.evm.token),
            amount: input.evm.amount,
          },
        }
      : input.evm.kind === "Approve"
        ? {
            Approve: {
              token: input.evm.token,
              spender: input.evm.spender,
              amount: input.evm.amount,
            },
          }
        : {
            ContractCall: {
              to: input.evm.to,
              calldata: input.evm.calldata,
              value: toOpt(input.evm.value),
            },
          };

  return {
    method: input.method,
    chain_id: BigInt(input.chainId),
    evm: evmIntent,
  };
}

function toPagination(pagination?: PaginationOptions): [] | [{ offset: [] | [bigint]; limit: [] | [bigint] }] {
  if (!pagination) {
    return [];
  }

  const offset = pagination.offset === undefined ? undefined : BigInt(pagination.offset);
  const limit = pagination.limit === undefined ? undefined : BigInt(pagination.limit);
  if (offset === undefined && limit === undefined) {
    return [];
  }

  return [{
    offset: toOpt(offset),
    limit: toOpt(limit),
  }];
}

function lifecycleVariant(status: PolicyLifecycleStatus): { Active: null } | { Inactive: null } {
  return toVariant(status);
}

function policyChangeStatusVariant(
  status: PolicyChangeStatus,
): { Pending: null } | { Approved: null } | { Rejected: null } {
  return toVariant(status);
}

function approvalDecisionVariant(decision: "Approve" | "Reject"): { Approve: null } | { Reject: null } {
  return decision === "Approve" ? toVariant("Approve") : toVariant("Reject");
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
    const raw = unwrapResult(
      await this.actor.submit_agent_wallet_request({
        wallet_id: input.walletId,
        explanation: input.explanation,
        dedup_key: toOpt(input.dedupKey),
        intent: toCandidIntent(input.intent),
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

  async listWalletRequests(
    walletId: string,
    pagination?: PaginationOptions,
  ): Promise<ListWalletRequestsResult> {
    const raw = unwrapResult(
      await this.actor.list_wallet_requests(walletId, toPagination(pagination)),
    );

    return {
      total: raw.total,
      items: raw.items.map(normalizeWalletRequest),
    };
  }

  async buildSignedEvmTransaction(
    input: BuildSignedEvmTransactionInput,
  ): Promise<BuildSignedEvmTransactionResult> {
    const raw = unwrapResult(
      await this.actor.build_signed_evm_transaction({
        request_id: input.requestId,
        nonce: input.nonce,
        gas_limit: input.gasLimit,
        max_fee_per_gas: input.maxFeePerGas,
        max_priority_fee_per_gas: input.maxPriorityFeePerGas,
      }),
    );

    return {
      requestId: raw.request_id,
      status: variantTag(raw.status) as RequestStatus,
      signedTx: {
        rawTxHex: raw.signed_tx.raw_tx_hex,
        txHash: raw.signed_tx.tx_hash,
        from: raw.signed_tx.from,
        chainId: Number(raw.signed_tx.chain_id),
        nonce: raw.signed_tx.nonce,
        gasLimit: raw.signed_tx.gas_limit,
        maxFeePerGas: raw.signed_tx.max_fee_per_gas,
        maxPriorityFeePerGas: raw.signed_tx.max_priority_fee_per_gas,
      },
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
    const requestState = await this.getRequest(input.requestId);
    if (
      requestState.request.status === "PaidAndDelivered" ||
      requestState.request.status === "PaymentFailed"
    ) {
      return requestState.request.status;
    }

    if (
      requestState.request.status !== "SignedPaymentPayload" &&
      requestState.request.status !== "SubmittedWithPaymentHeader"
    ) {
      throw new CanisterError(
        "state_ambiguous_retry_blocked",
        `x402 payment request ${input.requestId} is in ${requestState.request.status}`,
      );
    }

    return normalizeRequestStatus(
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
    );
  }

  async createPolicy(input: CreatePolicyInput): Promise<CreatePolicyResult> {
    const raw = unwrapResult(
      await this.actor.create_policy({
        owner_id: input.ownerId,
        chain_type: chainTypeVariant(input.chainType ?? "Evm"),
        spec: policySpecToCandid(input.spec),
      }),
    );

    return {
      head: normalizePolicyHead(raw.head),
      version: normalizePolicyVersionRecord(
        raw.version as Parameters<typeof normalizePolicyVersionRecord>[0],
      ),
    };
  }

  async getPolicy(policyId: string): Promise<PolicyHead> {
    const raw = unwrapResult(await this.actor.get_policy(policyId));
    return normalizePolicyHead(raw);
  }

  async getPolicyVersion(policyId: string, version?: bigint | number): Promise<PolicyVersionRecord> {
    const raw = unwrapResult(
      await this.actor.get_policy_version(
        policyId,
        version === undefined ? [] : [BigInt(version)],
      ),
    );
    return normalizePolicyVersionRecord(raw as Parameters<typeof normalizePolicyVersionRecord>[0]);
  }

  async listPolicies(
    status?: PolicyLifecycleStatus,
    pagination?: PaginationOptions,
  ): Promise<ListPoliciesResult> {
    const raw = await this.actor.list_policies(
      status === undefined ? [] : [lifecycleVariant(status)],
      toPagination(pagination),
    );

    return {
      total: raw.total,
      items: raw.items.map(normalizePolicyHead),
    };
  }

  async submitPolicyChange(input: SubmitPolicyChangeInput): Promise<PolicyChangeRequestRecord> {
    const raw = unwrapResult(
      await this.actor.submit_policy_change({
        policy_id: input.policyId,
        base_version: BigInt(input.baseVersion),
        proposed_spec: policySpecToCandid(input.proposedSpec),
        explanation: input.explanation,
      }),
    );

    return normalizePolicyChangeRecord(
      raw.change_request as Parameters<typeof normalizePolicyChangeRecord>[0],
    );
  }

  async approvePolicyChange(
    changeId: string,
    decision: "Approve" | "Reject",
  ): Promise<PolicyChangeRequestRecord> {
    const raw = unwrapResult(
      await this.actor.approve_policy_change(changeId, approvalDecisionVariant(decision)),
    );

    return normalizePolicyChangeRecord(raw as Parameters<typeof normalizePolicyChangeRecord>[0]);
  }

  async listPolicyChangeRequests(
    status?: PolicyChangeStatus,
    pagination?: PaginationOptions,
  ): Promise<ListPolicyChangeRequestsResult> {
    const raw = await this.actor.list_policy_change_requests(
      status === undefined ? [] : [policyChangeStatusVariant(status)],
      toPagination(pagination),
    );

    return {
      total: raw.total,
      items: raw.items.map((item) =>
        normalizePolicyChangeRecord(item as Parameters<typeof normalizePolicyChangeRecord>[0]),
      ),
    };
  }

  async listPolicyVersions(
    policyId: string,
    pagination?: PaginationOptions,
  ): Promise<ListPolicyVersionsResult> {
    const raw = await this.actor.list_policy_versions(policyId, toPagination(pagination));

    return {
      total: raw.total,
      items: raw.items.map((item) =>
        normalizePolicyVersionRecord(item as Parameters<typeof normalizePolicyVersionRecord>[0]),
      ),
    };
  }

  async activatePolicy(policyId: string): Promise<PolicyHead> {
    const raw = unwrapResult(await this.actor.activate_policy({ policy_id: policyId }));
    return normalizePolicyHead(raw as Parameters<typeof normalizePolicyHead>[0]);
  }

  async deactivatePolicy(policyId: string): Promise<PolicyHead> {
    const raw = unwrapResult(await this.actor.deactivate_policy({ policy_id: policyId }));
    return normalizePolicyHead(raw as Parameters<typeof normalizePolicyHead>[0]);
  }

  async setWalletPolicyBinding(input: SetWalletPolicyBindingInput): Promise<WalletPolicyBinding> {
    const raw = unwrapResult(
      await this.actor.set_wallet_policy_binding({
        wallet_id: input.walletId,
        policy_ids: input.policyIds,
      }),
    );

    return normalizeWalletPolicyBinding(raw);
  }

  async getWalletPolicyBinding(walletId: string): Promise<WalletPolicyBinding> {
    const raw = unwrapResult(await this.actor.get_wallet_policy_binding(walletId));
    return normalizeWalletPolicyBinding(raw);
  }

  async simulatePolicyDecision(input: SimulatePolicyDecisionInput): Promise<PolicyExplain> {
    const raw = unwrapResult(
      await this.actor.simulate_policy_decision({
        policy_ids: input.policyIds,
        method: input.method,
        intent: toCandidIntent(input.intent),
      }),
    );

    return normalizePolicyExplain(raw);
  }

  async pollForApproval(requestId: string, opts: PollOptions = {}): Promise<RequestStatus> {
    const timeoutMs = opts.timeoutMs ?? 300_000;
    const intervalMs = opts.intervalMs ?? 2_000;

    const result = await pollUntil(
      async () => {
        const request = await this.getRequest(requestId);
        return request.request.status;
      },
      (status) => status !== "PendingApproval" && status !== "Created",
      { timeoutMs, intervalMs },
    );

    return result ?? "PendingApproval";
  }
}
