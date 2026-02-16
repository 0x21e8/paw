import React, { useCallback, useEffect, useMemo, useState } from "react";
import { Principal } from "@icp-sdk/core/principal";
import { useWallet } from "../lib/AuthContext";
import { formatNs, truncate } from "../lib/format";
import { IconPlus, IconShield, IconX } from "../components/Icons";

interface PolicyHead {
  policy_id: string;
  owner_id: any;
  chain_type: any;
  active_version: bigint;
  status: any;
  created_at_ns: bigint;
  updated_at_ns: bigint;
  created_by_delegated_agent: boolean;
}

interface PolicyExample {
  id: string;
  name: string;
  description: string;
  spec: any;
}

interface WalletPolicyBinding {
  policy_ids: string[];
  wallet_id: string;
  updated_at_ns: bigint;
}

const POLICY_EXAMPLES: PolicyExample[] = [
  {
    id: "allow_small_usdc_allowlist",
    name: "Allowlisted Small USDC Transfers",
    description: "Auto-approve Base mainnet USDC transfers up to 100 USDC to trusted counterparties.",
    spec: {
      rules: [
        {
          id: "allow_small_usdc_to_trusted",
          method: "eth_sendTransaction",
          action: { Allow: null },
          require_approval: false,
          conditions: [
            { field_source: { Tx: null }, field: "chain_id", operator: { Eq: null }, value: { Nat: 8453 } },
            { field_source: { Tx: null }, field: "token", operator: { Eq: null }, value: { Text: "0xa0b86991c6218b36c1d19d4a2e9eb0ce3606eb48" } },
            { field_source: { Tx: null }, field: "to", operator: { In: null }, value: { ConditionSetRef: "trusted_counterparties" } },
            { field_source: { Tx: null }, field: "amount", operator: { Lte: null }, value: { Nat: 100000000 } }
          ]
        }
      ],
      condition_sets: [
        {
          id: "trusted_counterparties",
          values: [
            "0x1111111111111111111111111111111111111111",
            "0x2222222222222222222222222222222222222222"
          ]
        }
      ],
      aggregations: []
    }
  },
  {
    id: "auto_approve_small_escalate_medium_deny_large",
    name: "Tiered Amount Controls",
    description: "Auto-approve small transfers, escalate medium transfers for human approval, and deny large transfers.",
    spec: {
      rules: [
        {
          id: "deny_large_usdc",
          method: "eth_sendTransaction",
          action: { Deny: null },
          require_approval: false,
          conditions: [
            { field_source: { Tx: null }, field: "chain_id", operator: { Eq: null }, value: { Nat: 8453 } },
            { field_source: { Tx: null }, field: "token", operator: { Eq: null }, value: { Text: "0xa0b86991c6218b36c1d19d4a2e9eb0ce3606eb48" } },
            { field_source: { Tx: null }, field: "amount", operator: { Gte: null }, value: { Nat: 5000000001 } }
          ]
        },
        {
          id: "allow_small_usdc",
          method: "eth_sendTransaction",
          action: { Allow: null },
          require_approval: false,
          conditions: [
            { field_source: { Tx: null }, field: "chain_id", operator: { Eq: null }, value: { Nat: 8453 } },
            { field_source: { Tx: null }, field: "token", operator: { Eq: null }, value: { Text: "0xa0b86991c6218b36c1d19d4a2e9eb0ce3606eb48" } },
            { field_source: { Tx: null }, field: "amount", operator: { Lte: null }, value: { Nat: 250000000 } }
          ]
        },
        {
          id: "escalate_medium_usdc",
          method: "eth_sendTransaction",
          action: { Allow: null },
          require_approval: true,
          conditions: [
            { field_source: { Tx: null }, field: "chain_id", operator: { Eq: null }, value: { Nat: 8453 } },
            { field_source: { Tx: null }, field: "token", operator: { Eq: null }, value: { Text: "0xa0b86991c6218b36c1d19d4a2e9eb0ce3606eb48" } },
            { field_source: { Tx: null }, field: "amount", operator: { Gte: null }, value: { Nat: 250000001 } },
            { field_source: { Tx: null }, field: "amount", operator: { Lte: null }, value: { Nat: 5000000000 } }
          ]
        }
      ],
      condition_sets: [],
      aggregations: []
    }
  },
  {
    id: "deny_blocklisted_counterparties",
    name: "Counterparty Blocklist",
    description: "Fail closed for blocklisted recipient addresses while allowing normal Base transfers under a ceiling.",
    spec: {
      rules: [
        {
          id: "deny_blocklisted_counterparty",
          method: "eth_sendTransaction",
          action: { Deny: null },
          require_approval: false,
          conditions: [
            { field_source: { Tx: null }, field: "chain_id", operator: { Eq: null }, value: { Nat: 8453 } },
            { field_source: { Tx: null }, field: "to", operator: { In: null }, value: { ConditionSetRef: "blocked_counterparties" } }
          ]
        },
        {
          id: "allow_general_base_transfer",
          method: "eth_sendTransaction",
          action: { Allow: null },
          require_approval: false,
          conditions: [
            { field_source: { Tx: null }, field: "chain_id", operator: { Eq: null }, value: { Nat: 8453 } },
            { field_source: { Tx: null }, field: "amount", operator: { Lte: null }, value: { Nat: 1000000000 } }
          ]
        }
      ],
      condition_sets: [
        {
          id: "blocked_counterparties",
          values: [
            "0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "0xbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
          ]
        }
      ],
      aggregations: []
    }
  },
  {
    id: "x402_allowlisted_payments",
    name: "x402 Allowlisted Payments",
    description: "Auto-approve x402 payments only for approved origins, network, asset, payee, and max amount.",
    spec: {
      rules: [
        {
          id: "allow_x402_vendor_payment",
          method: "eth_sendTransaction",
          action: { Allow: null },
          require_approval: false,
          conditions: [
            { field_source: { X402: null }, field: "resource_origin", operator: { In: null }, value: { ConditionSetRef: "approved_resource_origins" } },
            { field_source: { X402: null }, field: "network", operator: { Eq: null }, value: { Text: "eip155:8453" } },
            { field_source: { X402: null }, field: "asset", operator: { Eq: null }, value: { Text: "0xa0b86991c6218b36c1d19d4a2e9eb0ce3606eb48" } },
            { field_source: { X402: null }, field: "pay_to", operator: { Eq: null }, value: { Text: "0x4444444444444444444444444444444444444444" } },
            { field_source: { X402: null }, field: "amount", operator: { Lte: null }, value: { Nat: 5000000 } }
          ]
        }
      ],
      condition_sets: [
        {
          id: "approved_resource_origins",
          values: [
            "https://api.vendor-a.example",
            "https://api.vendor-b.example"
          ]
        }
      ],
      aggregations: []
    }
  },
  {
    id: "hourly_spend_window_cap",
    name: "Hourly Spend Window Cap",
    description: "Auto-approve individual transfers up to a per-transfer cap and enforce an hourly cumulative spend ceiling.",
    spec: {
      rules: [
        {
          id: "allow_under_transfer_cap",
          method: "eth_sendTransaction",
          action: { Allow: null },
          require_approval: false,
          conditions: [
            { field_source: { Tx: null }, field: "chain_id", operator: { Eq: null }, value: { Nat: 8453 } },
            { field_source: { Tx: null }, field: "amount", operator: { Lte: null }, value: { Nat: 2500000000 } }
          ]
        }
      ],
      condition_sets: [],
      aggregations: [
        {
          id: "hourly_tx_amount",
          metric: "sum(tx.amount)",
          window_seconds: 3600,
          group_by: [],
          filters: [],
          limit: 10000000000
        }
      ]
    }
  }
];

export function PoliciesPage() {
  const { call, principal, selectedWallet } = useWallet();
  const [policies, setPolicies] = useState<PolicyHead[]>([]);
  const [loading, setLoading] = useState(true);
  const [showCreate, setShowCreate] = useState(false);
  const [expandedId, setExpandedId] = useState<string | null>(null);
  const [versionSpec, setVersionSpec] = useState<any>(null);
  const [walletBindingPolicyIds, setWalletBindingPolicyIds] = useState<string[]>([]);
  const [walletBindingLoading, setWalletBindingLoading] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [pendingAction, setPendingAction] = useState<string | null>(null);

  const selectedWalletId = selectedWallet?.wallet_id ?? null;
  const selectedWalletOwnerId = useMemo(
    () => principalText(selectedWallet?.owner_principal),
    [selectedWallet?.owner_principal]
  );

  const isWalletBound = useMemo(
    () => new Set(walletBindingPolicyIds),
    [walletBindingPolicyIds]
  );

  const canBindForSelectedWallet = Boolean(
    principal &&
      selectedWalletId &&
      selectedWalletOwnerId &&
      principal === selectedWalletOwnerId
  );

  const load = useCallback(async () => {
    setLoading(true);
    setActionError(null);

    try {
      const res = await call("list_policies", [], [{ limit: [50n], offset: [] }]);
      setPolicies(res.items);
    } catch (e) {
      console.warn("Could not load policies:", e);
      setActionError(e instanceof Error ? e.message : "Failed to load policies");
      setPolicies([]);
    } finally {
      setLoading(false);
    }

    if (!selectedWalletId) {
      setWalletBindingPolicyIds([]);
      setWalletBindingLoading(false);
      return;
    }

    setWalletBindingLoading(true);
    try {
      const binding = await call<WalletPolicyBinding>("get_wallet_policy_binding", selectedWalletId);
      setWalletBindingPolicyIds(binding.policy_ids);
    } catch (e) {
      console.warn("Could not load wallet policy binding:", e);
      if (isWalletBindingNotFoundError(e)) {
        setWalletBindingPolicyIds([]);
      } else {
        setActionError(e instanceof Error ? e.message : "Failed to load wallet policy binding");
      }
    } finally {
      setWalletBindingLoading(false);
    }
  }, [call, selectedWalletId]);

  useEffect(() => {
    void load();
  }, [load]);

  async function viewVersion(policyId: string) {
    if (expandedId === policyId) {
      setExpandedId(null);
      setVersionSpec(null);
      return;
    }
    try {
      const res = await call("get_policy_version", policyId, []);
      setVersionSpec(res.spec);
      setExpandedId(policyId);
    } catch (e) {
      console.warn("Could not load policy version:", e);
    }
  }

  function isPolicyActive(policy: PolicyHead): boolean {
    return Object.keys(policy.status)[0] === "Active";
  }

  function isPolicyOwner(policy: PolicyHead): boolean {
    return principal !== null && principalText(policy.owner_id) === principal;
  }

  function isPending(action: string, policyId: string): boolean {
    return pendingAction === `${action}:${policyId}`;
  }

  async function runAction(
    action: string,
    policyId: string,
    execute: () => Promise<unknown>,
  ) {
    setPendingAction(`${action}:${policyId}`);
    setActionError(null);
    try {
      await execute();
      await load();
    } catch (error) {
      setActionError(error instanceof Error ? error.message : "Action failed");
    } finally {
      setPendingAction(null);
    }
  }

  async function togglePolicyLifecycle(policy: PolicyHead) {
    if (!isPolicyOwner(policy)) {
      setActionError("Only policy owner can change lifecycle state");
      return;
    }
    const action = isPolicyActive(policy) ? "deactivate_policy" : "activate_policy";
    await runAction("lifecycle", policy.policy_id, async () => {
      await call(action, { policy_id: policy.policy_id });
    });
  }

  async function toggleWalletBinding(policyId: string) {
    if (!selectedWalletId || !selectedWallet) {
      setActionError("Select a wallet to manage binding");
      return;
    }
    if (!canBindForSelectedWallet) {
      setActionError("Only wallet owner can bind policies");
      return;
    }

    const bound = isWalletBound.has(policyId);
    const nextPolicyIds = bound
      ? walletBindingPolicyIds.filter((id) => id !== policyId)
      : Array.from(new Set([...walletBindingPolicyIds, policyId]));

    await runAction("binding", policyId, async () => {
      await call("set_wallet_policy_binding", {
        wallet_id: selectedWalletId,
        policy_ids: nextPolicyIds,
      });
    });
  }

  const tableColumnCount = 9;
  const selectedWalletLabel = selectedWallet?.label ?? "No wallet selected";

  return (
    <div>
      <div className="page-header animate-in">
        <h1>Policies</h1>
        <p>Manage policy rules for your wallets</p>
        <p style={{ marginTop: "var(--space-1)", color: "var(--text-tertiary)" }}>
          Selected wallet: {selectedWalletLabel}
        </p>
      </div>

      <div style={{ marginBottom: "var(--space-5)", display: "flex", justifyContent: "flex-end" }}>
        <button
          className="btn btn-primary animate-in stagger-1"
          onClick={() => setShowCreate(true)}
          disabled={!selectedWalletId}
          title={selectedWalletId ? "Create policy for selected wallet owner" : "Select a wallet first"}
        >
          <IconPlus style={{ width: 14, height: 14 }} />
          Create Policy
        </button>
      </div>

      <div className="card animate-in stagger-2">
        {actionError && (
          <div style={{ padding: "var(--space-4) var(--space-6)", color: "var(--danger)", fontSize: "var(--text-sm)" }}>
            {actionError}
          </div>
        )}
        {loading ? (
          <div className="card-body">
            {[1, 2, 3].map((i) => (
              <div key={i} className="skeleton" style={{ height: 48, marginBottom: 8 }} />
            ))}
          </div>
        ) : policies.length === 0 ? (
          <div className="empty-state">
            <IconShield style={{ width: 48, height: 48 }} />
            <h3>No policies yet</h3>
            <p>Create your first policy to control agent transaction behavior.</p>
          </div>
        ) : (
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Policy ID</th>
                  <th>Chain</th>
                  <th>Version</th>
                  <th>Status</th>
                  <th>Provenance</th>
                  <th>Wallet Binding</th>
                  <th>Owner</th>
                  <th>Created</th>
                  <th></th>
                </tr>
              </thead>
              <tbody>
                {policies.map((p) => {
                  const statusKey = Object.keys(p.status)[0];
                  const active = statusKey === "Active";
                  const isBound = isWalletBound.has(p.policy_id);
                  const isOwnerPolicy = isPolicyOwner(p);
                  return (
                    <React.Fragment key={p.policy_id}>
                      <tr>
                        <td>
                          <code className="mono">{truncate(p.policy_id, 8, 6)}</code>
                        </td>
                        <td>
                          <span className="badge badge-info">EVM</span>
                        </td>
                        <td>
                          <span className="mono">v{Number(p.active_version)}</span>
                        </td>
                        <td>
                          <span className={`badge ${active ? "badge-accent" : "badge-neutral"}`}>
                            <span className={`status-dot ${active ? "active" : "inactive"}`} />
                            {statusKey}
                          </span>
                        </td>
                        <td>
                          <span className={`badge ${p.created_by_delegated_agent ? "badge-warning" : "badge-info"}`}>
                            {p.created_by_delegated_agent ? "Agent-created draft" : "Owner-created"}
                          </span>
                        </td>
                        <td>
                          {walletBindingLoading && selectedWalletId ? (
                            <span className="badge badge-neutral">Loading</span>
                          ) : selectedWalletId ? (
                            <span className={`badge ${isBound ? "badge-accent" : "badge-neutral"}`}>
                              <span className={`status-dot ${isBound ? "active" : "inactive"}`} />
                              {isBound ? "Bound" : "Unbound"}
                            </span>
                          ) : (
                            <span style={{ color: "var(--text-tertiary)" }}>No wallet selected</span>
                          )}
                        </td>
                        <td>
                          <code className="mono">{truncate(principalText(p.owner_id), 10, 6)}</code>
                        </td>
                        <td style={{ color: "var(--text-tertiary)" }}>{formatNs(p.created_at_ns)}</td>
                        <td>
                          <div style={{ display: "flex", gap: "var(--space-1)", flexWrap: "wrap", justifyContent: "flex-end" }}>
                            <button
                              className="btn btn-ghost btn-sm"
                              onClick={() => viewVersion(p.policy_id)}
                            >
                              {expandedId === p.policy_id ? "Hide" : "View"}
                            </button>
                            <button
                              className="btn btn-sm btn-secondary"
                              onClick={() => void togglePolicyLifecycle(p)}
                              disabled={isPending("lifecycle", p.policy_id) || !isOwnerPolicy}
                              title={isOwnerPolicy ? "" : "Only policy owner can activate/deactivate"}
                            >
                              {isPending("lifecycle", p.policy_id)
                                ? "..."
                                : active
                                  ? "Deactivate"
                                  : "Activate"}
                            </button>
                            <button
                              className="btn btn-sm btn-secondary"
                              onClick={() => void toggleWalletBinding(p.policy_id)}
                              disabled={
                                isPending("binding", p.policy_id) ||
                                !selectedWalletId ||
                                !canBindForSelectedWallet
                              }
                              title={
                                selectedWalletId
                                  ? canBindForSelectedWallet
                                    ? (isBound ? "Unbind from selected wallet" : "Bind to selected wallet")
                                    : "Only wallet owner can bind policies"
                                  : "Select a wallet to manage binding"
                              }
                            >
                              {isPending("binding", p.policy_id)
                                ? "..."
                                : isBound
                                  ? "Unbind"
                                  : "Bind"}
                            </button>
                          </div>
                        </td>
                      </tr>
                      {expandedId === p.policy_id && versionSpec && (
                        <tr>
                          <td colSpan={tableColumnCount} style={{ padding: 0 }}>
                            <div style={{
                              background: "var(--bg-root)",
                              padding: "var(--space-4) var(--space-6)",
                              borderTop: "1px solid var(--border-subtle)",
                            }}>
                              <div style={{ fontSize: "var(--text-xs)", color: "var(--text-tertiary)", marginBottom: "var(--space-2)", textTransform: "uppercase", letterSpacing: "0.06em" }}>
                                Policy Spec (v{Number(p.active_version)})
                              </div>
                              <pre style={{
                                fontFamily: "var(--font-mono)",
                                fontSize: "var(--text-xs)",
                                color: "var(--text-secondary)",
                                whiteSpace: "pre-wrap",
                                lineHeight: 1.6,
                              }}>
                                {JSON.stringify(versionSpec, (_, v) =>
                                  typeof v === "bigint" ? v.toString() : v, 2
                                )}
                              </pre>
                            </div>
                          </td>
                        </tr>
                      )}
                    </React.Fragment>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      </div>

      {/* Create Policy Dialog */}
      {showCreate && (
        <CreatePolicyDialog
          ownerPrincipal={selectedWallet?.owner_principal}
          ownerWalletLabel={selectedWallet?.label}
          onClose={() => setShowCreate(false)}
          onCreated={load}
        />
      )}
    </div>
  );
}

function principalText(value: any): string {
  if (!value) return "";
  if (typeof value === "string") return value;
  if (typeof value?.toText === "function") return value.toText();
  return String(value);
}

function asPrincipal(value: any): Principal {
  if (typeof value === "string") {
    return Principal.fromText(value);
  }
  if (typeof value?.toText === "function") return value;
  throw new Error("Invalid principal");
}

function isWalletBindingNotFoundError(error: unknown): boolean {
  const message = error instanceof Error ? error.message : String(error ?? "");
  return message.includes("policy_binding_not_found");
}

function CreatePolicyDialog({
  onClose,
  onCreated,
  ownerPrincipal,
  ownerWalletLabel,
}: {
  onClose: () => void;
  onCreated: () => void;
  ownerPrincipal: any;
  ownerWalletLabel?: string;
}) {
  const { call } = useWallet();
  const [selectedExampleId, setSelectedExampleId] = useState(POLICY_EXAMPLES[0].id);
  const [ruleJson, setRuleJson] = useState(formatSpecJson(POLICY_EXAMPLES[0].spec));
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const ownerPrincipalText = principalText(ownerPrincipal);
  const canCreate = Boolean(ownerPrincipalText);

  function applyExample(exampleId: string) {
    const selected = POLICY_EXAMPLES.find((example) => example.id === exampleId);
    if (!selected) return;
    setSelectedExampleId(selected.id);
    setRuleJson(formatSpecJson(selected.spec));
  }

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    if (!ownerPrincipalText) {
      setError("Select a wallet first to determine the policy owner.");
      return;
    }

    setSubmitting(true);
    setError(null);
    try {
      const spec = JSON.parse(ruleJson);
      const processed = processSpec(spec);
      await call("create_policy", {
        chain_type: { Evm: null },
        owner_id: asPrincipal(ownerPrincipalText),
        spec: processed,
      });
      onCreated();
      onClose();
    } catch (e: any) {
      setError(e?.message ?? "Failed to create policy");
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <div className="dialog-backdrop" onClick={(e) => e.target === e.currentTarget && onClose()}>
      <div className="dialog">
        <div className="dialog-header" style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
          <h3>Create Policy</h3>
          <button className="btn btn-ghost btn-icon btn-sm" onClick={onClose}>
            <IconX style={{ width: 16, height: 16 }} />
          </button>
        </div>
        <form onSubmit={handleSubmit}>
          <div className="dialog-body">
            <div className="form-group">
              <label className="form-label">Policy Owner</label>
              <input className="form-input" value={ownerPrincipalText || "No wallet selected"} readOnly />
              {ownerWalletLabel ? (
                <div style={{ color: "var(--text-tertiary)", fontSize: "var(--text-xs)", lineHeight: 1.5 }}>
                  Wallet: {ownerWalletLabel}
                </div>
              ) : null}
            </div>
            <div className="form-group">
              <label className="form-label">Example Policy</label>
              <select
                className="form-input"
                value={selectedExampleId}
                onChange={(e) => applyExample(e.target.value)}
              >
                {POLICY_EXAMPLES.map((example) => (
                  <option key={example.id} value={example.id}>
                    {example.name}
                  </option>
                ))}
              </select>
              <div style={{ color: "var(--text-tertiary)", fontSize: "var(--text-xs)", lineHeight: 1.5 }}>
                {POLICY_EXAMPLES.find((example) => example.id === selectedExampleId)?.description}
              </div>
            </div>
            <div className="form-group">
              <label className="form-label">Policy Spec (JSON)</label>
              <textarea
                className="form-input"
                value={ruleJson}
                onChange={(e) => setRuleJson(e.target.value)}
                rows={16}
                style={{ fontFamily: "var(--font-mono)", fontSize: "var(--text-xs)" }}
              />
            </div>
            {error && (
              <div style={{ color: "var(--danger)", fontSize: "var(--text-sm)" }}>{error}</div>
            )}
          </div>
          <div className="dialog-footer">
            <button type="button" className="btn btn-secondary" onClick={onClose}>
              Cancel
            </button>
            <button type="submit" className="btn btn-primary" disabled={submitting || !canCreate}>
              {submitting ? "Creating..." : "Create Policy"}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}

function formatSpecJson(spec: any): string {
  return JSON.stringify(spec, (_, v) => (typeof v === "bigint" ? v.toString() : v), 2);
}

/** Recursively convert Nat values to BigInt for Candid serialization */
function processSpec(obj: any): any {
  if (obj === null || obj === undefined) return obj;
  if (typeof obj === "number") return obj;
  if (typeof obj === "string") return obj;
  if (typeof obj === "boolean") return obj;
  if (Array.isArray(obj)) return obj.map(processSpec);
  if (typeof obj === "object") {
    const result: any = {};
    for (const [k, v] of Object.entries(obj)) {
      if (k === "Nat" && typeof v === "number") {
        result[k] = BigInt(v);
      } else if (k === "Nat" && typeof v === "string" && /^[0-9]+$/.test(v)) {
        result[k] = BigInt(v);
      } else {
        result[k] = processSpec(v);
      }
    }
    return result;
  }
  return obj;
}
