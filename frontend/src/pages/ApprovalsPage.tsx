import React, { useEffect, useState, useCallback } from "react";
import { useWallet } from "../lib/AuthContext";
import { formatNs, truncate, statusLabel, statusBadge } from "../lib/format";
import { IconCheck, IconX } from "../components/Icons";

export function ApprovalsPage() {
  const { call } = useWallet();
  const [approvals, setApprovals] = useState<any[]>([]);
  const [loading, setLoading] = useState(true);
  const [expanded, setExpanded] = useState<string | null>(null);
  const [expandedDetail, setExpandedDetail] = useState<any>(null);
  const [actionInFlight, setActionInFlight] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const res = await call("list_pending_approvals", [{ limit: [100n], offset: [] }]);
      setApprovals(res.items);
    } catch (e) {
      console.warn("Could not load approvals:", e);
    } finally {
      setLoading(false);
    }
  }, [call]);

  useEffect(() => { load(); }, [load]);

  async function handleExpand(requestId: string) {
    if (expanded === requestId) {
      setExpanded(null);
      setExpandedDetail(null);
      return;
    }
    try {
      const res = await call("get_request", requestId);
      setExpandedDetail(res.request);
      setExpanded(requestId);
    } catch (e) {
      console.warn("Could not load request:", e);
    }
  }

  async function handleDecision(requestId: string, decision: "Approve" | "Reject") {
    setActionInFlight(requestId);
    try {
      await call("submit_request_approval", requestId, { [decision]: null });
      // Remove from list after approval/rejection
      setApprovals((prev) => prev.filter((a) => a.request_id !== requestId));
      if (expanded === requestId) {
        setExpanded(null);
        setExpandedDetail(null);
      }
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
        <p>Review and approve pending agent wallet requests</p>
      </div>

      <div className="card animate-in stagger-1">
        {loading ? (
          <div className="card-body">
            {[1, 2, 3].map((i) => (
              <div key={i} className="skeleton" style={{ height: 56, marginBottom: 8 }} />
            ))}
          </div>
        ) : approvals.length === 0 ? (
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
                {approvals.map((item) => (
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
                          {truncate(item.agent_principal.toText?.() ?? String(item.agent_principal), 8, 5)}
                        </code>
                      </td>
                      <td style={{ color: "var(--text-tertiary)" }}>
                        {formatNs(item.created_at_ns)}
                      </td>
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

                    {expanded === item.request_id && expandedDetail && (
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
    </div>
  );
}

function RequestDetail({ request }: { request: any }) {
  const intent = request.intent;
  const evmKey = Object.keys(intent.evm)[0];
  const evmData = intent.evm[evmKey];

  return (
    <div style={{
      background: "var(--bg-root)",
      padding: "var(--space-5) var(--space-6)",
      borderTop: "1px solid var(--border-subtle)",
      display: "grid",
      gridTemplateColumns: "1fr 1fr",
      gap: "var(--space-4)",
    }}>
      <DetailField label="Wallet ID" value={request.wallet_id ?? "—"} mono />
      <DetailField label="Intent Type" value={evmKey} />
      <DetailField label="Chain" value={`evm:${intent.chain_id}`} />
      <DetailField label="Method" value={intent.method} mono />
      {evmData.to && <DetailField label="To" value={evmData.to} mono />}
      {evmData.amount && <DetailField label="Amount" value={evmData.amount} mono />}
      {evmData.token && <DetailField label="Token" value={typeof evmData.token === "object" ? evmData.token[0] ?? "native" : evmData.token} mono />}
      {evmData.spender && <DetailField label="Spender" value={evmData.spender} mono />}
      {evmData.calldata && <DetailField label="Calldata" value={truncate(evmData.calldata, 12, 8)} mono />}
      <DetailField label="Explanation" value={request.explanation} span2 />
      <DetailField
        label="Policy Decision"
        value={Object.keys(request.policy_decision)[0]}
        badge={statusBadge(request.policy_decision)}
      />
      <DetailField label="Reason" value={request.policy_explain?.reason_code ?? "—"} mono />
    </div>
  );
}

function DetailField({ label, value, mono, span2, badge }: {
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
        <div style={{
          fontSize: "var(--text-sm)",
          color: "var(--text-primary)",
          fontFamily: mono ? "var(--font-mono)" : undefined,
          wordBreak: "break-all",
        }}>
          {value}
        </div>
      )}
    </div>
  );
}
