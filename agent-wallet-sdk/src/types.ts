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
  canisterId: string;
  host: string;
  identityPath?: string;
  identity?: IdentityLike;
  inviteId?: string;
  inviteSecret?: string;
  defaultFacilitatorUrl?: string;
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
  toPem(): string;
  getPrincipal(): unknown;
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

export interface SignedPayload {
  canonicalPayload: string;
  signatureHex: string;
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

export interface WalletInfo {
  principal: string;
  walletId: string;
  evmAddress: string;
}

export interface PollOptions {
  timeoutMs?: number;
  intervalMs?: number;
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
  get_signed_payload(requestId: string): Promise<
    CandidResult<{
      signed_payload: {
        canonical_payload: string;
        signature_hex: string;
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
}
