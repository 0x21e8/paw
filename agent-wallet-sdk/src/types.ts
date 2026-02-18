export type RequestStatus =
  | "SignedPaymentPayload"
  | "Failed"
  | "PaymentFailed"
  | "PaidAndDelivered"
  | "Confirmed"
  | "Approved"
  | "Rejected"
  | "SubmittedWithPaymentHeader"
  | "Cancelled"
  | "PendingApproval"
  | "Processing"
  | "Created";

export type PolicyDecision = "AutoApprove" | "Deny" | "Escalate";
export type PolicyLifecycleStatus = "Active" | "Inactive";
export type PolicyChangeStatus = "Pending" | "Approved" | "Rejected";
export type PolicyAction = "Allow" | "Deny";
export type FieldSource = "Tx" | "X402" | "System" | "Aggregation";
export type ConditionOperator = "Eq" | "In" | "NotIn" | "Lte" | "Gte";
export type ChainType = "Evm";

export type ConditionValue =
  | { kind: "Text"; value: string }
  | { kind: "Nat"; value: bigint }
  | { kind: "TextList"; value: string[] }
  | { kind: "ConditionSetRef"; value: string };

export interface PolicyCondition {
  fieldSource: FieldSource;
  field: string;
  operator: ConditionOperator;
  value: ConditionValue;
}

export interface PolicyRule {
  id: string;
  method: string;
  action: PolicyAction;
  requireApproval: boolean;
  conditions: PolicyCondition[];
}

export interface ConditionSet {
  id: string;
  values: string[];
}

export interface AggregationFilter {
  field: string;
  op: ConditionOperator;
  value: ConditionValue;
}

export interface AggregationRule {
  id: string;
  metric: string;
  windowSeconds: bigint;
  groupBy: string[];
  filters: AggregationFilter[];
  limit: bigint;
}

export interface PolicySpec {
  rules: PolicyRule[];
  conditionSets: ConditionSet[];
  aggregations: AggregationRule[];
}

export interface PolicyHead {
  policyId: string;
  ownerId: unknown;
  createdBy: unknown;
  createdByDelegatedAgent: boolean;
  chainType: ChainType;
  status: PolicyLifecycleStatus;
  activeVersion: bigint;
  createdAtNs: bigint;
  updatedAtNs: bigint;
}

export interface PolicyVersionRecord {
  policyId: string;
  version: bigint;
  spec: PolicySpec;
  createdBy: unknown;
  createdByDelegatedAgent: boolean;
  createdAtNs: bigint;
}

export interface PolicyChangeRequestRecord {
  changeId: string;
  policyId: string;
  baseVersion: bigint;
  proposedSpec: PolicySpec;
  explanation: string;
  proposedBy: unknown;
  status: PolicyChangeStatus;
  decidedBy?: unknown;
  createdAtNs: bigint;
  decidedAtNs?: bigint;
}

export interface WalletPolicyBinding {
  walletId: string;
  policyIds: string[];
  updatedAtNs: bigint;
}

export type TxFinalityStatus = "Failed" | "Confirmed" | "Cancelled";

export type X402PaymentResult = "PaymentFailed" | "PaidAndDelivered";

export type X402PaymentFailureSource = "Facilitator" | "ProtectedResource";

export interface PolicyExplain {
  decision: PolicyDecision;
  evaluatedPolicies: string[];
  failedConditions: string[];
  matchedRules: string[];
  reasonCode: string;
}

export interface ApiError {
  reason_code: string;
  message: string;
}

export type CandidResult<T> =
  | { Ok: T; __kind__?: "Ok" }
  | { Err: ApiError; __kind__?: "Err" };

export interface X402Capability {
  scheme: string;
  network: string;
}

export interface AgentWalletConfig {
  canisterId?: string;
  host?: string;
  identityPath?: string;
  identity?: IdentityLike;
  inviteUrl?: string;
  inviteId?: string;
  inviteSecret?: string;
  configPath?: string;
  defaultFacilitatorUrl?: string;
  requireChallengeFacilitator?: boolean;
  allowedFacilitatorUrls?: string[];
  facilitatorCapabilities?: X402Capability[];
  approvalPollIntervalMs?: number;
  defaultApprovalTimeoutMs?: number;
  actor?: AgentWalletActor;
  createActor?: (input: {
    canisterId: string;
    host: string;
    identity: IdentityLike;
  }) => Promise<AgentWalletActor>;
}

export interface IdentityLike {
  getPrincipal(): unknown;
  toJSON?(): unknown;
  toPem?(): string;
}

export interface ClaimInviteInput {
  inviteId: string;
  inviteSecret: string;
  labelOverride?: string;
}

export interface SubmitRequestInput {
  walletId: string;
  explanation: string;
  dedupKey?: string;
  intent: {
    method: string;
    chainId: number;
    evm:
      | { kind: "Transfer"; to: string; amount: string; token?: string }
      | { kind: "Approve"; token: string; spender: string; amount: string }
      | { kind: "ContractCall"; to: string; calldata: string; value?: string };
  };
}

export interface SubmitX402PaymentRequestInput {
  walletId: string;
  explanation: string;
  paymentRequiredHeader: string;
  resourceOrigin: string;
  facilitatorUrl: string;
  dedupKey?: string;
}

export interface SubmitRequestResult {
  requestId: string;
  status: RequestStatus;
  policyDecision: PolicyDecision;
  policyExplain: PolicyExplain;
}

export interface CreatePolicyInput {
  ownerId: unknown;
  chainType?: ChainType;
  spec: PolicySpec;
}

export interface CreatePolicyResult {
  head: PolicyHead;
  version: PolicyVersionRecord;
}

export interface SubmitPolicyChangeInput {
  policyId: string;
  baseVersion: bigint | number;
  proposedSpec: PolicySpec;
  explanation: string;
}

export interface SetWalletPolicyBindingInput {
  walletId: string;
  policyIds: string[];
}

export interface SimulatePolicyDecisionInput {
  policyIds: string[];
  method: string;
  intent: SubmitRequestInput["intent"];
}

export interface PaginationOptions {
  offset?: bigint | number;
  limit?: bigint | number;
}

export interface ListPoliciesResult {
  items: PolicyHead[];
  total: bigint;
}

export interface ListPolicyChangeRequestsResult {
  items: PolicyChangeRequestRecord[];
  total: bigint;
}

export interface ListPolicyVersionsResult {
  items: PolicyVersionRecord[];
  total: bigint;
}

export interface BuildX402PaymentHeaderInput {
  requestId: string;
  nonce: string;
  facilitatorUrl: string;
  supportedCapabilities: X402Capability[];
}

export interface BuildX402PaymentHeaderResult {
  requestId: string;
  status: RequestStatus;
  paymentHeader: string;
}

export interface BuildSignedEvmTransactionInput {
  requestId: string;
  nonce: string;
  gasLimit: string;
  maxFeePerGas: string;
  maxPriorityFeePerGas: string;
}

export interface SignedEvmTransaction {
  rawTxHex: string;
  txHash: string;
  from: string;
  chainId: number;
  nonce: string;
  gasLimit: string;
  maxFeePerGas: string;
  maxPriorityFeePerGas: string;
}

export interface BuildSignedEvmTransactionResult {
  requestId: string;
  status: RequestStatus;
  signedTx: SignedEvmTransaction;
}

export interface SubmitTxFinalityInput {
  requestId: string;
  status: TxFinalityStatus;
  blockNumber?: bigint;
  reason?: string;
}

export interface SubmitX402PaymentResultInput {
  requestId: string;
  submissionId: string;
  result: X402PaymentResult;
  failureSource?: X402PaymentFailureSource;
  failureDetail?: string;
  paymentResponse?: string;
}

export interface AgentWalletRequest {
  id: string;
  status: RequestStatus;
  policyDecision: PolicyDecision;
  policyExplain: PolicyExplain;
  explanation: string;
  createdAtNs: bigint;
  updatedAtNs: bigint;
  walletId: string;
  txHash?: string;
  dedupKey?: string;
  terminalBlockNumber?: bigint;
}

export interface GetRequestResult {
  request: AgentWalletRequest;
  auditEventsTotal: bigint;
  auditEvents: unknown[];
}

export interface ListWalletRequestsResult {
  items: AgentWalletRequest[];
  total: bigint;
}

export interface WalletInfo {
  principal: string;
  walletId: string;
  evmAddress: string;
}

export interface PollOptions {
  timeoutMs?: number;
  intervalMs?: number;
}

export interface RawTransactionProvider {
  request(input: {
    method: string;
    params: unknown[];
  }): Promise<unknown>;
}

export interface ExecuteRequestOptions {
  waitForApproval?: boolean | PollOptions;
}

export interface ExecuteRequestResult {
  requestId: string;
  signedTx: SignedEvmTransaction;
  broadcastTxHash: string;
  callbackStatus: RequestStatus;
}

export interface PaymentOptions {
  explanation?: string;
  dedupKey?: string;
  approvalTimeoutMs?: number;
  facilitatorUrl?: string;
}

export interface TransferInput {
  chainId: number;
  token?: string;
  to: string;
  amount: string;
  explanation: string;
  dedupKey?: string;
  walletId?: string;
}

export interface ApproveInput {
  chainId: number;
  token: string;
  spender: string;
  amount: string;
  explanation: string;
  dedupKey?: string;
  walletId?: string;
}

export interface ContractCallInput {
  chainId: number;
  to: string;
  calldata: string;
  value?: string;
  explanation: string;
  dedupKey?: string;
  walletId?: string;
}

export interface AgentWalletActor {
  claim_agent_invite(input: {
    invite_id: string;
    invite_secret: string;
    label_override: [] | [string];
  }): Promise<CandidResult<unknown>>;
  list_my_wallets(input: [] | [unknown]): Promise<{
    total: bigint;
    items: Array<{
      wallet_id: string;
      evm_address: string;
      agent_principal: [] | [unknown];
    }>;
  }>;
  submit_agent_wallet_request(input: {
    wallet_id: string;
    explanation: string;
    dedup_key: [] | [string];
    intent: {
      method: string;
      chain_id: bigint;
      evm:
        | { Transfer: { to: string; token: [] | [string]; amount: string } }
        | { Approve: { token: string; spender: string; amount: string } }
        | { ContractCall: { to: string; calldata: string; value: [] | [string] } };
    };
  }): Promise<
    CandidResult<{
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
    }>
  >;
  submit_x402_payment_request(input: {
    wallet_id: string;
    explanation: string;
    payment_required_header: string;
    resource_origin: string;
    facilitator_url: string;
    dedup_key: [] | [string];
  }): Promise<
    CandidResult<{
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
    }>
  >;
  build_x402_payment_header(input: {
    request_id: string;
    nonce: string;
    facilitator_url: string;
    supported_capabilities: Array<{ scheme: string; network: string }>;
  }): Promise<
    CandidResult<{
      request_id: string;
      status: unknown;
      payment_header: string;
    }>
  >;
  submit_x402_payment_result(input: {
    request_id: string;
    submission_id: string;
    result: { PaymentFailed: null } | { PaidAndDelivered: null };
    failure_source: [] | [{ Facilitator: null } | { ProtectedResource: null }];
    failure_detail: [] | [string];
    payment_response: [] | [string];
  }): Promise<CandidResult<unknown>>;
  get_request(requestId: string, pagination: [] | [unknown]): Promise<
    CandidResult<{
      request: {
        id: string;
        status: unknown;
        policy_decision: unknown;
        terminal_block_number: [] | [bigint];
        explanation: string;
        created_at_ns: bigint;
        updated_at_ns: bigint;
        wallet_id: string;
        tx_hash: [] | [string];
        dedup_key: [] | [string];
        policy_explain: {
          decision: unknown;
          evaluated_policies: string[];
          failed_conditions: string[];
          matched_rules: string[];
          reason_code: string;
        };
      };
      audit_events_total: bigint;
      audit_events: unknown[];
    }>
  >;
  list_wallet_requests(
    walletId: string,
    pagination: [] | [{ offset: [] | [bigint]; limit: [] | [bigint] }],
  ): Promise<
    CandidResult<{
      total: bigint;
      items: Array<{
        id: string;
        status: unknown;
        policy_decision: unknown;
        terminal_block_number: [] | [bigint];
        explanation: string;
        terminal_reason: [] | [string];
        signed_tx: [] | [unknown];
        agent_principal: unknown;
        updated_at_ns: bigint;
        x402_payment: [] | [unknown];
        policy_explain: {
          decision: unknown;
          evaluated_policies: string[];
          failed_conditions: string[];
          matched_rules: string[];
          reason_code: string;
        };
        spend_hold_released_at_ns: [] | [bigint];
        created_at_ns: bigint;
        intent: unknown;
        dedup_key: [] | [string];
        tx_hash: [] | [string];
        wallet_id: string;
        submitted_by: unknown;
      }>;
    }>
  >;
  build_signed_evm_transaction(input: {
    request_id: string;
    nonce: string;
    gas_limit: string;
    max_fee_per_gas: string;
    max_priority_fee_per_gas: string;
  }): Promise<
    CandidResult<{
      request_id: string;
      status: unknown;
      signed_tx: {
        raw_tx_hex: string;
        tx_hash: string;
        from: string;
        chain_id: bigint;
        nonce: string;
        gas_limit: string;
        max_fee_per_gas: string;
        max_priority_fee_per_gas: string;
      };
    }>
  >;
  submit_tx_hash_callback(input: {
    request_id: string;
    tx_hash: string;
  }): Promise<CandidResult<unknown>>;
  submit_tx_finality_callback(input: {
    request_id: string;
    status: { Failed: null } | { Confirmed: null } | { Cancelled: null };
    block_number: [] | [bigint];
    reason: [] | [string];
  }): Promise<CandidResult<unknown>>;
  create_policy(input: {
    owner_id: unknown;
    chain_type: { Evm: null };
    spec: {
      rules: Array<{
        id: string;
        method: string;
        action: { Allow: null } | { Deny: null };
        require_approval: boolean;
        conditions: Array<{
          field_source:
            | { Tx: null }
            | { X402: null }
            | { System: null }
            | { Aggregation: null };
          field: string;
          operator: { Eq: null } | { In: null } | { NotIn: null } | { Lte: null } | { Gte: null };
          value:
            | { Text: string }
            | { Nat: bigint }
            | { TextList: string[] }
            | { ConditionSetRef: string };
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
          value:
            | { Text: string }
            | { Nat: bigint }
            | { TextList: string[] }
            | { ConditionSetRef: string };
        }>;
        limit: bigint;
      }>;
    };
  }): Promise<
    CandidResult<{
      head: {
        policy_id: string;
        owner_id: unknown;
        created_by: unknown;
        created_by_delegated_agent: boolean;
        chain_type: { Evm: null };
        status: { Active: null } | { Inactive: null };
        active_version: bigint;
        created_at_ns: bigint;
        updated_at_ns: bigint;
      };
      version: {
        policy_id: string;
        version: bigint;
        spec: unknown;
        created_by: unknown;
        created_by_delegated_agent: boolean;
        created_at_ns: bigint;
      };
    }>
  >;
  get_policy(policyId: string): Promise<
    CandidResult<{
      policy_id: string;
      owner_id: unknown;
      created_by: unknown;
      created_by_delegated_agent: boolean;
      chain_type: { Evm: null };
      status: { Active: null } | { Inactive: null };
      active_version: bigint;
      created_at_ns: bigint;
      updated_at_ns: bigint;
    }>
  >;
  get_policy_version(policyId: string, version: [] | [bigint]): Promise<
    CandidResult<{
      policy_id: string;
      version: bigint;
      spec: unknown;
      created_by: unknown;
      created_by_delegated_agent: boolean;
      created_at_ns: bigint;
    }>
  >;
  list_policies(
    status: [] | [{ Active: null } | { Inactive: null }],
    pagination: [] | [{ offset: [] | [bigint]; limit: [] | [bigint] }],
  ): Promise<{
    total: bigint;
    items: Array<{
      policy_id: string;
      owner_id: unknown;
      created_by: unknown;
      created_by_delegated_agent: boolean;
      chain_type: { Evm: null };
      status: { Active: null } | { Inactive: null };
      active_version: bigint;
      created_at_ns: bigint;
      updated_at_ns: bigint;
    }>;
  }>;
  submit_policy_change(input: {
    policy_id: string;
    base_version: bigint;
    proposed_spec: unknown;
    explanation: string;
  }): Promise<
    CandidResult<{
      change_request: {
        change_id: string;
        policy_id: string;
        base_version: bigint;
        proposed_spec: unknown;
        explanation: string;
        proposed_by: unknown;
        status: { Pending: null } | { Approved: null } | { Rejected: null };
        decided_by: [] | [unknown];
        created_at_ns: bigint;
        decided_at_ns: [] | [bigint];
      };
    }>
  >;
  approve_policy_change(
    changeId: string,
    decision: { Approve: null } | { Reject: null },
  ): Promise<
    CandidResult<{
      change_id: string;
      policy_id: string;
      base_version: bigint;
      proposed_spec: unknown;
      explanation: string;
      proposed_by: unknown;
      status: { Pending: null } | { Approved: null } | { Rejected: null };
      decided_by: [] | [unknown];
      created_at_ns: bigint;
      decided_at_ns: [] | [bigint];
    }>
  >;
  list_policy_change_requests(
    status: [] | [{ Pending: null } | { Approved: null } | { Rejected: null }],
    pagination: [] | [{ offset: [] | [bigint]; limit: [] | [bigint] }],
  ): Promise<{
    total: bigint;
    items: Array<{
      change_id: string;
      policy_id: string;
      base_version: bigint;
      proposed_spec: unknown;
      explanation: string;
      proposed_by: unknown;
      status: { Pending: null } | { Approved: null } | { Rejected: null };
      decided_by: [] | [unknown];
      created_at_ns: bigint;
      decided_at_ns: [] | [bigint];
    }>;
  }>;
  list_policy_versions(
    policyId: string,
    pagination: [] | [{ offset: [] | [bigint]; limit: [] | [bigint] }],
  ): Promise<{
    total: bigint;
    items: Array<{
      policy_id: string;
      version: bigint;
      spec: unknown;
      created_by: unknown;
      created_by_delegated_agent: boolean;
      created_at_ns: bigint;
    }>;
  }>;
  activate_policy(input: { policy_id: string }): Promise<CandidResult<unknown>>;
  deactivate_policy(input: { policy_id: string }): Promise<CandidResult<unknown>>;
  set_wallet_policy_binding(input: {
    wallet_id: string;
    policy_ids: string[];
  }): Promise<CandidResult<{ wallet_id: string; policy_ids: string[]; updated_at_ns: bigint }>>;
  get_wallet_policy_binding(walletId: string): Promise<
    CandidResult<{ wallet_id: string; policy_ids: string[]; updated_at_ns: bigint }>
  >;
  simulate_policy_decision(input: {
    policy_ids: string[];
    method: string;
    intent: {
      method: string;
      chain_id: bigint;
      evm:
        | { Transfer: { to: string; token: [] | [string]; amount: string } }
        | { Approve: { token: string; spender: string; amount: string } }
        | { ContractCall: { to: string; calldata: string; value: [] | [string] } };
    };
  }): Promise<
    CandidResult<{
      decision: unknown;
      evaluated_policies: string[];
      failed_conditions: string[];
      matched_rules: string[];
      reason_code: string;
    }>
  >;
}
