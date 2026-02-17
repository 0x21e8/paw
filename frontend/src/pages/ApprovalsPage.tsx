import React, { useCallback, useEffect, useState } from "react";
import { useWallet } from "../lib/AuthContext";
import { formatNs, truncate, statusLabel, statusBadge } from "../lib/format";
import { IconCheck, IconList, IconX } from "../components/Icons";

type Variant = Record<string, null> | string;

type PendingApprovalItem = {
  request_id: string;
  agent_principal: any;
  updated_at_ns: bigint | number;
  created_at_ns: bigint | number;
};

type ListPendingApprovalsResponse = {
  items: PendingApprovalItem[];
  total: bigint | number;
};

type WalletRequest = {
  id: string;
  wallet_id: string;
  agent_principal: any;
  status: Variant;
  policy_decision: Variant;
  created_at_ns: bigint | number;
  updated_at_ns: bigint | number;
  explanation: string;
  intent: any;
  policy_explain?: { reason_code?: string };
};

type ListWalletRequestsResponse = {
  items: WalletRequest[];
  total: bigint | number;
};

type AuditEvent = {
  reason_code: string;
  timestamp_ns: bigint | number;
};

type GetRequestResponse = {
  request: WalletRequest;
  audit_events: AuditEvent[];
  audit_events_total: bigint | number;
};

type ApprovalHistoryItem = WalletRequest & {
  wallet_label: string;
  approval_decision: "Approved" | "Rejected";
  decision_at_ns: bigint | number;
};

const DEFAULT_PAGE = [{ limit: [100n], offset: [] }];

function variantKey(value: Variant | undefined | null): string {
  if (!value) return "";
  return typeof value === "string" ? value : Object.keys(value)[0] ?? "";
}

function toBigInt(value: bigint | number | string | undefined | null): bigint {
  if (typeof value === "bigint") return value;
  if (typeof value === "number") return BigInt(Math.trunc(value));
  if (typeof value === "string" && value.length > 0) return BigInt(value);
  return 0n;
}

function principalToText(principal: any): string {
  return principal?.toText?.() ?? String(principal);
}

function fallbackApprovalDecision(status: Variant): "Approved" | "Rejected" | null {
  const key = variantKey(status);
  if (key === "Rejected") return "Rejected";
  if (key === "PendingApproval" || key === "Created" || key === "Cancelled") return null;
  return "Approved";
}

export function ApprovalsPage() {
  const { call, wallets } = useWallet();

  const [pendingApprovals, setPendingApprovals] = useState<PendingApprovalItem[]>([]);
  const [approvalHistory, setApprovalHistory] = useState<ApprovalHistoryItem[]>([]);

  const [loadingPending, setLoadingPending] = useState(true);
  const [loadingHistory, setLoadingHistory] = useState(true);
  const [pendingError, setPendingError] = useState<string | null>(null);
  const [historyError, setHistoryError] = useState<string | null>(null);

  const [expandedRequestId, setExpandedRequestId] = useState<string | null>(null);
  const [expandedDetail, setExpandedDetail] = useState<any>(null);
  const [actionInFlight, setActionInFlight] = useState<string | null>(null);

  const loadPendingApprovals = useCallback(async () => {
    setLoadingPending(true);
    setPendingError(null);
    try {
      const res = await call<ListPendingApprovalsResponse>("list_pending_approvals", DEFAULT_PAGE);
      setPendingApprovals(res.items ?? []);
    } catch (e) {
      console.warn("Could not load pending approvals:", e);
      setPendingApprovals([]);
      setPendingError("Could not load pending approvals.");
    } finally {
      setLoadingPending(false);
    }
  }, [call]);

  const loadApprovalHistory = useCallback(async () => {
    setLoadingHistory(true);
    setHistoryError(null);

    if (wallets.length === 0) {
      setApprovalHistory([]);
      setLoadingHistory(false);
      return;
    }

    try {
      const responses = await Promise.all(
        wallets.map((wallet) =>
          call<ListWalletRequestsResponse>("list_wallet_requests", wallet.wallet_id, DEFAULT_PAGE)
        )
      );

      const candidates = responses
        .flatMap((response, index) => {
          const wallet = wallets[index];
          return (response.items ?? []).map((request) => ({
            ...request,
            wallet_label: wallet.label,
          }));
        })
        .filter((request) => {
          const decision = variantKey(request.policy_decision);
          return decision === "Escalate" && variantKey(request.status) !== "PendingApproval";
        });

      const resolvedHistory = await Promise.all(
        candidates.map(async (candidate) => {
          try {
            const detail = await call<GetRequestResponse>("get_request", candidate.id);
            const approvalEvent = (detail.audit_events ?? []).find(
              (event) =>
                event.reason_code === "approval_approved" ||
                event.reason_code === "approval_rejected"
            );

            if (approvalEvent) {
              return {
                ...candidate,
                approval_decision:
                  approvalEvent.reason_code === "approval_rejected"
                    ? "Rejected"
                    : "Approved",
                decision_at_ns: approvalEvent.timestamp_ns,
              } satisfies ApprovalHistoryItem;
            }
          } catch (detailError) {
            console.warn(`Could not load audit trail for request ${candidate.id}:`, detailError);
          }

          const fallback = fallbackApprovalDecision(candidate.status);
          if (!fallback) {
            return null;
          }

          return {
            ...candidate,
            approval_decision: fallback,
            decision_at_ns: candidate.updated_at_ns,
          } satisfies ApprovalHistoryItem;
        })
      );

      const historyItems = resolvedHistory
        .filter((item): item is ApprovalHistoryItem => item !== null)
        .sort((left, right) => {
          const leftTime = toBigInt(left.decision_at_ns);
          const rightTime = toBigInt(right.decision_at_ns);
          if (leftTime === rightTime) return 0;
          return rightTime > leftTime ? 1 : -1;
        });

      setApprovalHistory(historyItems);
    } catch (e) {
      console.warn("Could not load approval history:", e);
      setApprovalHistory([]);
      setHistoryError("Could not load approval history.");
    } finally {
      setLoadingHistory(false);
    }
  }, [call, wallets]);

  useEffect(() => {
    void loadPendingApprovals();
    void loadApprovalHistory();
  }, [loadApprovalHistory, loadPendingApprovals]);

  async function handleExpand(requestId: string) {
    if (expandedRequestId === requestId) {
      setExpandedRequestId(null);
      setExpandedDetail(null);
      return;
    }

    try {
      const res = await call<{ request: WalletRequest }>("get_request", requestId);
      setExpandedDetail(res.request);
      setExpandedRequestId(requestId);
    } catch (e) {
      console.warn("Could not load request details:", e);
    }
  }

  async function handleDecision(requestId: string, decision: "Approve" | "Reject") {
    setActionInFlight(requestId);
    try {
      await call("submit_request_approval", requestId, { [decision]: null });
      if (expandedRequestId === requestId) {
        setExpandedRequestId(null);
        setExpandedDetail(null);
      }
      await Promise.all([loadPendingApprovals(), loadApprovalHistory()]);
    } catch (e) {
      console.warn("Failed to submit decision:", e);
    } finally {
      setActionInFlight(null);
    }
  }

  return (
    <div>
      <div className="page-header animate-in">
        <h1>Approvals</h1>
        <p>Review pending approvals and decision history in one place.</p>
      </div>

      <div className="card animate-in stagger-1" style={{ marginBottom: "var(--space-6)" }}>
        <div className="card-header">
          <h2>Pending Approvals</h2>
          <button className="btn btn-ghost btn-sm" onClick={loadPendingApprovals} disabled={loadingPending}>
            Refresh
          </button>
        </div>
        {pendingError && (
          <div className="card-body" style={{ color: "var(--danger)" }}>
            {pendingError}
          </div>
        )}
        {loadingPending ? (
          <div className="card-body">
            {[1, 2, 3].map((i) => (
              <div key={i} className="skeleton" style={{ height: 56, marginBottom: 8 }} />
            ))}
          </div>
        ) : pendingApprovals.length === 0 ? (
          <div className="empty-state">
            <IconCheck style={{ width: 48, height: 48 }} />
            <h3>All caught up</h3>
            <p>No pending approvals at the moment.</p>
          </div>
        ) : (
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Request ID</th>
                  <th>Agent</th>
                  <th>Created</th>
                  <th style={{ textAlign: "right" }}>Actions</th>
                </tr>
              </thead>
              <tbody>
                {pendingApprovals.map((item) => (
                  <React.Fragment key={item.request_id}>
                    <tr>
                      <td>
                        <button
                          className="address"
                          onClick={() => handleExpand(item.request_id)}
                          style={{ border: "none", background: "none", cursor: "pointer", fontFamily: "var(--font-mono)", fontSize: "var(--text-xs)", color: "var(--text-accent)" }}
                        >
                          {truncate(item.request_id, 8, 6)}
                        </button>
                      </td>
                      <td>
                        <code className="mono" style={{ fontSize: "var(--text-xs)", color: "var(--text-secondary)" }}>
                          {truncate(principalToText(item.agent_principal), 8, 5)}
                        </code>
                      </td>
                      <td style={{ color: "var(--text-tertiary)" }}>{formatNs(item.created_at_ns)}</td>
                      <td style={{ textAlign: "right" }}>
                        <div style={{ display: "flex", gap: "var(--space-2)", justifyContent: "flex-end" }}>
                          <button
                            className="btn btn-primary btn-sm"
                            disabled={actionInFlight === item.request_id}
                            onClick={() => handleDecision(item.request_id, "Approve")}
                          >
                            <IconCheck style={{ width: 12, height: 12 }} />
                            Approve
                          </button>
                          <button
                            className="btn btn-danger btn-sm"
                            disabled={actionInFlight === item.request_id}
                            onClick={() => handleDecision(item.request_id, "Reject")}
                          >
                            <IconX style={{ width: 12, height: 12 }} />
                            Reject
                          </button>
                        </div>
                      </td>
                    </tr>
                    {expandedRequestId === item.request_id && expandedDetail && (
                      <tr>
                        <td colSpan={4} style={{ padding: 0 }}>
                          <RequestDetail request={expandedDetail} />
                        </td>
                      </tr>
                    )}
                  </React.Fragment>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>

      <div className="card animate-in stagger-2">
        <div className="card-header">
          <h2>Approval History</h2>
          <button className="btn btn-ghost btn-sm" onClick={loadApprovalHistory} disabled={loadingHistory}>
            Refresh
          </button>
        </div>
        {historyError && (
          <div className="card-body" style={{ color: "var(--danger)" }}>
            {historyError}
          </div>
        )}
        {loadingHistory ? (
          <div className="card-body">
            {[1, 2, 3].map((i) => (
              <div key={i} className="skeleton" style={{ height: 44, marginBottom: 8 }} />
            ))}
          </div>
        ) : approvalHistory.length === 0 ? (
          <div className="empty-state">
            <IconList style={{ width: 48, height: 48 }} />
            <h3>No decisions yet</h3>
            <p>Approved and rejected escalated requests will appear here.</p>
          </div>
        ) : (
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Request ID</th>
                  <th>Wallet</th>
                  <th>Agent</th>
                  <th>Decision</th>
                  <th>Updated</th>
                </tr>
              </thead>
              <tbody>
                {approvalHistory.map((item) => (
                  <React.Fragment key={item.id}>
                    <tr>
                      <td>
                        <button
                          className="address"
                          onClick={() => handleExpand(item.id)}
                          style={{ border: "none", background: "none", cursor: "pointer", fontFamily: "var(--font-mono)", fontSize: "var(--text-xs)", color: "var(--text-accent)" }}
                        >
                          {truncate(item.id, 8, 6)}
                        </button>
                      </td>
                      <td>
                        <div style={{ display: "grid", gap: 2 }}>
                          <span>{item.wallet_label}</span>
                          <code className="mono" style={{ fontSize: "var(--text-xs)", color: "var(--text-tertiary)" }}>
                            {truncate(item.wallet_id, 8, 6)}
                          </code>
                        </div>
                      </td>
                      <td>
                        <code className="mono" style={{ fontSize: "var(--text-xs)", color: "var(--text-secondary)" }}>
                          {truncate(principalToText(item.agent_principal), 8, 5)}
                        </code>
                      </td>
                      <td>
                        <span className={`badge badge-${statusBadge(item.approval_decision)}`}>
                          {statusLabel(item.approval_decision)}
                        </span>
                      </td>
                      <td style={{ color: "var(--text-tertiary)" }}>{formatNs(item.decision_at_ns)}</td>
                    </tr>
                    {expandedRequestId === item.id && expandedDetail && (
                      <tr>
                        <td colSpan={5} style={{ padding: 0 }}>
                          <RequestDetail request={expandedDetail} />
                        </td>
                      </tr>
                    )}
                  </React.Fragment>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>
    </div>
  );
}

function RequestDetail({ request }: { request: WalletRequest }) {
  const evm = request.intent?.evm ?? {};
  const evmKey = Object.keys(evm)[0] ?? "Unknown";
  const evmData = evm[evmKey] ?? {};

  return (
    <div
      style={{
        background: "var(--bg-root)",
        padding: "var(--space-5) var(--space-6)",
        borderTop: "1px solid var(--border-subtle)",
        display: "grid",
        gridTemplateColumns: "1fr 1fr",
        gap: "var(--space-4)",
      }}
    >
      <DetailField label="Wallet ID" value={request.wallet_id ?? "—"} mono />
      <DetailField label="Status" value={statusLabel(request.status)} badge={statusBadge(request.status)} />
      <DetailField label="Intent Type" value={evmKey} />
      <DetailField label="Chain" value={`evm:${request.intent?.chain_id ?? "—"}`} />
      <DetailField label="Method" value={request.intent?.method ?? "—"} mono />
      {evmData.to && <DetailField label="To" value={evmData.to} mono />}
      {evmData.amount && <DetailField label="Amount" value={evmData.amount} mono />}
      {evmData.token && <DetailField label="Token" value={typeof evmData.token === "object" ? evmData.token[0] ?? "native" : evmData.token} mono />}
      {evmData.spender && <DetailField label="Spender" value={evmData.spender} mono />}
      {evmData.calldata && <DetailField label="Calldata" value={truncate(evmData.calldata, 12, 8)} mono />}
      <DetailField label="Explanation" value={request.explanation ?? "—"} span2 />
      <DetailField label="Policy Decision" value={variantKey(request.policy_decision)} badge={statusBadge(request.policy_decision)} />
      <DetailField label="Reason" value={request.policy_explain?.reason_code ?? "—"} mono />
    </div>
  );
}

function DetailField({
  label,
  value,
  mono,
  span2,
  badge,
}: {
  label: string;
  value: string;
  mono?: boolean;
  span2?: boolean;
  badge?: string;
}) {
  return (
    <div style={{ gridColumn: span2 ? "1 / -1" : undefined }}>
      <div style={{ fontSize: "var(--text-xs)", color: "var(--text-tertiary)", marginBottom: 2, textTransform: "uppercase", letterSpacing: "0.06em" }}>
        {label}
      </div>
      {badge ? (
        <span className={`badge badge-${badge}`}>{value}</span>
      ) : (
        <div
          style={{
            fontSize: "var(--text-sm)",
            color: "var(--text-primary)",
            fontFamily: mono ? "var(--font-mono)" : undefined,
            wordBreak: "break-all",
          }}
        >
          {value}
        </div>
      )}
    </div>
  );
}
