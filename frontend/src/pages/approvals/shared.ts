export type Variant = Record<string, null> | string;

export type CandidOpt<T> = [] | [T];

export type PendingApprovalItem = {
  request_id: string;
  agent_principal: unknown;
  updated_at_ns: bigint | number;
  created_at_ns: bigint | number;
};

export type ListPendingApprovalsResponse = {
  items: PendingApprovalItem[];
  total: bigint | number;
};

export type PolicyExplain = {
  decision: Variant;
  reason_code: string;
};

export type WalletRequest = {
  id: string;
  wallet_id: string;
  agent_principal: unknown;
  submitted_by: unknown;
  status: Variant;
  policy_decision: Variant;
  created_at_ns: bigint | number;
  updated_at_ns: bigint | number;
  explanation: string;
  intent: {
    method: string;
    chain_id: bigint | number;
    evm: Record<string, unknown>;
  };
  policy_explain: PolicyExplain;
  tx_hash: CandidOpt<string>;
  terminal_reason: CandidOpt<string>;
  terminal_block_number: CandidOpt<bigint | number>;
  signed_tx: CandidOpt<{
    from: string;
    nonce: string;
    gas_limit: string;
    max_priority_fee_per_gas: string;
    max_fee_per_gas: string;
    chain_id: bigint | number;
    tx_hash: string;
  }>;
};

export type ListWalletRequestsResponse = {
  items: WalletRequest[];
  total: bigint | number;
};

export type AuditEvent = {
  actor: unknown;
  reason_code: string;
  timestamp_ns: bigint | number;
  from_status: CandidOpt<Variant>;
  to_status: CandidOpt<Variant>;
  event_type: Variant;
};

export type GetRequestResponse = {
  request: WalletRequest;
  audit_events: AuditEvent[];
  audit_events_total: bigint | number;
};

export type GetWalletResponse = {
  wallet: {
    wallet_id: string;
    label: string;
    evm_address: string;
  };
};

export type ApprovalHistoryItem = WalletRequest & {
  wallet_label: string;
  approval_decision: "Approved" | "Rejected";
  decision_at_ns: bigint | number;
};

export type ApprovalDecision = "Approve" | "Reject";

export const DEFAULT_PAGE = [{ limit: [100n], offset: [] }];

export function variantKey(value: Variant | undefined | null): string {
  if (!value) return "";
  return typeof value === "string" ? value : Object.keys(value)[0] ?? "";
}

export function optionValue<T>(
  value: CandidOpt<T> | T | null | undefined,
): T | null {
  if (Array.isArray(value)) {
    return value.length > 0 ? (value[0] ?? null) : null;
  }
  return value ?? null;
}

export function toBigInt(
  value: bigint | number | string | undefined | null,
): bigint {
  if (typeof value === "bigint") return value;
  if (typeof value === "number") return BigInt(Math.trunc(value));
  if (typeof value === "string" && value.length > 0) return BigInt(value);
  return 0n;
}

export function principalToText(principal: unknown): string {
  if (principal && typeof principal === "object" && "toText" in principal) {
    const maybePrincipal = principal as { toText?: () => string };
    if (typeof maybePrincipal.toText === "function") {
      return maybePrincipal.toText();
    }
  }
  return String(principal ?? "");
}

const CHAIN_NAMES: Record<string, string> = {
  "1": "Ethereum",
  "10": "Optimism",
  "56": "BNB Smart Chain",
  "137": "Polygon",
  "42161": "Arbitrum",
  "43114": "Avalanche",
  "8453": "Base",
  "11155111": "Sepolia",
  "84532": "Base Sepolia",
};

export function chainName(chainId: bigint | number | string): string {
  const key = String(chainId);
  return CHAIN_NAMES[key] ?? `Chain ${key}`;
}

export function fallbackApprovalDecision(
  status: Variant,
): "Approved" | "Rejected" | null {
  const key = variantKey(status);
  if (key === "Rejected") return "Rejected";
  if (key === "PendingApproval" || key === "Created" || key === "Cancelled") {
    return null;
  }
  return "Approved";
}

const REASON_EXPLANATIONS: Record<string, string> = {
  policy_default_owner_approval:
    "This policy requires a human owner to approve before execution.",
  policy_escalate_allow_requires_approval:
    "A matching policy rule allows this action, but still requires human approval.",
};

export function reasonExplanation(reasonCode: string): string {
  if (!reasonCode) return "Reason code unavailable.";
  return (
    REASON_EXPLANATIONS[reasonCode] ??
    "Approval was requested by policy. Review request details before deciding."
  );
}
