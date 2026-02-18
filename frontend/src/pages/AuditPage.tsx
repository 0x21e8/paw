import React, { useState, useCallback } from "react";
import { useWallet } from "../lib/AuthContext";
import { formatNs, truncate, statusLabel, statusBadge, timeAgo } from "../lib/format";
import { IconList } from "../components/Icons";

export function AuditPage() {
  const { call, selectedWallet } = useWallet();
  const [requestId, setRequestId] = useState("");
  const [request, setRequest] = useState<any>(null);
  const [walletAddress, setWalletAddress] = useState<string | null>(null);
  const [events, setEvents] = useState<any[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const loadRequest = useCallback(async (id: string) => {
    if (!id.trim()) return;
    setLoading(true);
    setError(null);
    try {
      const res = await call("get_request", id.trim(), []);
      setRequest(res.request);
      if (res.request?.wallet_id) {
        try {
          const walletRes = await call("get_wallet", res.request.wallet_id);
          setWalletAddress(walletRes.wallet?.evm_address ?? null);
        } catch {
          setWalletAddress(null);
        }
      } else {
        setWalletAddress(null);
      }
      setEvents(res.audit_events ?? []);
    } catch (e: any) {
      setError(e?.message ?? "Request not found");
      setRequest(null);
      setWalletAddress(null);
      setEvents([]);
    } finally {
      setLoading(false);
    }
  }, [call]);

  function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    loadRequest(requestId);
  }

  return (
    <div>
      <div className="page-header animate-in">
        <h1>Audit Trail</h1>
        <p>
          Inspect request lifecycle events
          {selectedWallet ? ` for wallet ${selectedWallet.label}` : ""}.
        </p>
      </div>

      {/* Search */}
      <form onSubmit={handleSubmit} className="animate-in stagger-1" style={{ marginBottom: "var(--space-6)" }}>
        <div style={{ display: "flex", gap: "var(--space-3)" }}>
          <input
            className="form-input"
            style={{ flex: 1 }}
            placeholder="Enter request ID..."
            value={requestId}
            onChange={(e) => setRequestId(e.target.value)}
          />
          <button className="btn btn-primary" type="submit" disabled={loading || !requestId.trim()}>
            {loading ? "Loading..." : "Inspect"}
          </button>
        </div>
      </form>

      {error && (
        <div className="card animate-in" style={{ marginBottom: "var(--space-6)" }}>
          <div className="card-body" style={{ color: "var(--danger)" }}>
            {error}
          </div>
        </div>
      )}

      {request && (
        <>
          {/* Request summary */}
          <div className="card animate-in" style={{ marginBottom: "var(--space-6)" }}>
            <div className="card-header">
              <h2>Request</h2>
              <span className={`badge badge-${statusBadge(request.status)}`}>
                {statusLabel(request.status)}
              </span>
            </div>
            <div className="card-body" style={{ display: "grid", gridTemplateColumns: "1fr 1fr 1fr", gap: "var(--space-5)" }}>
              <AuditField label="Request ID" value={request.id} mono />
              <AuditField label="Wallet ID" value={request.wallet_id ?? "—"} mono />
              <AuditField label="Wallet Address" value={walletAddress ?? "—"} mono />
              <AuditField label="Agent" value={truncate(request.agent_principal?.toText?.() ?? String(request.agent_principal), 8, 5)} mono />
              <AuditField label="Created" value={formatNs(request.created_at_ns)} />
              <AuditField label="Intent" value={Object.keys(request.intent.evm)[0]} />
              <AuditField label="Chain" value={`evm:${request.intent.chain_id}`} mono />
              <AuditField label="Method" value={request.intent.method} mono />
              <AuditField label="Policy Decision" value={Object.keys(request.policy_decision)[0]} />
              <AuditField label="Reason Code" value={request.policy_explain?.reason_code ?? "—"} mono />
              {request.tx_hash?.[0] && (
                <AuditField label="Tx Hash" value={truncate(request.tx_hash[0], 10, 8)} mono />
              )}
              <div style={{ gridColumn: "1 / -1" }}>
                <AuditField label="Explanation" value={request.explanation} />
              </div>
            </div>
          </div>

          {/* Timeline */}
          <div className="card animate-in stagger-1">
            <div className="card-header">
              <h2>Audit Events</h2>
              <span style={{ fontSize: "var(--text-xs)", color: "var(--text-tertiary)" }}>
                {events.length} event{events.length !== 1 ? "s" : ""}
              </span>
            </div>
            {events.length === 0 ? (
              <div className="empty-state" style={{ padding: "var(--space-8)" }}>
                <IconList style={{ width: 32, height: 32 }} />
                <p>No audit events recorded</p>
              </div>
            ) : (
              <div className="card-body" style={{ padding: 0 }}>
                <div className="audit-timeline">
                  {events.map((evt, i) => {
                    const eventType = Object.keys(evt.event_type)[0];
                    return (
                      <div key={i} className="audit-event" style={{
                        display: "grid",
                        gridTemplateColumns: "140px 1fr",
                        gap: "var(--space-4)",
                        padding: "var(--space-4) var(--space-6)",
                        borderBottom: i < events.length - 1 ? "1px solid var(--border-subtle)" : "none",
                        position: "relative",
                      }}>
                        {/* Timeline dot */}
                        <div style={{
                          position: "absolute",
                          left: 132,
                          top: "50%",
                          transform: "translateY(-50%)",
                          width: 8,
                          height: 8,
                          borderRadius: "50%",
                          background: eventTypeColor(eventType),
                          boxShadow: `0 0 8px ${eventTypeColor(eventType)}40`,
                          zIndex: 1,
                        }} />
                        {i < events.length - 1 && (
                          <div style={{
                            position: "absolute",
                            left: 135,
                            top: "60%",
                            width: 2,
                            height: "calc(100% - 10px)",
                            background: "var(--border-subtle)",
                          }} />
                        )}

                        <div style={{ textAlign: "right", paddingRight: "var(--space-4)" }}>
                          <div style={{ fontSize: "var(--text-xs)", color: "var(--text-tertiary)" }}>
                            {formatNs(evt.timestamp_ns)}
                          </div>
                          <div style={{ fontSize: "var(--text-xs)", color: "var(--text-tertiary)", opacity: 0.6 }}>
                            {timeAgo(evt.timestamp_ns)}
                          </div>
                        </div>

                        <div style={{ paddingLeft: "var(--space-4)" }}>
                          <div style={{ fontSize: "var(--text-sm)", fontWeight: 500, marginBottom: 2 }}>
                            {formatEventType(eventType)}
                          </div>
                          <div style={{ fontSize: "var(--text-xs)", color: "var(--text-tertiary)", display: "flex", gap: "var(--space-3)", flexWrap: "wrap" }}>
                            {evt.from_status?.[0] && evt.to_status?.[0] && (
                              <span>
                                <span className={`badge badge-${statusBadge(evt.from_status[0])} btn-sm`} style={{ marginRight: 4 }}>
                                  {statusLabel(evt.from_status[0])}
                                </span>
                                &rarr;
                                <span className={`badge badge-${statusBadge(evt.to_status[0])} btn-sm`} style={{ marginLeft: 4 }}>
                                  {statusLabel(evt.to_status[0])}
                                </span>
                              </span>
                            )}
                            <span className="mono">{evt.reason_code}</span>
                          </div>
                          <div style={{ fontSize: "var(--text-xs)", color: "var(--text-tertiary)", marginTop: 2 }}>
                            by <code className="mono">{truncate(evt.actor?.toText?.() ?? String(evt.actor), 6, 4)}</code>
                          </div>
                        </div>
                      </div>
                    );
                  })}
                </div>
              </div>
            )}
          </div>
        </>
      )}

      {!request && !error && !loading && (
        <div className="card animate-in stagger-2">
          <div className="empty-state">
            <IconList style={{ width: 48, height: 48 }} />
            <h3>Search for a request</h3>
            <p>Enter a request ID to inspect its full lifecycle and audit events.</p>
          </div>
        </div>
      )}
    </div>
  );
}

function AuditField({ label, value, mono }: { label: string; value: string; mono?: boolean }) {
  return (
    <div>
      <div style={{ fontSize: "var(--text-xs)", color: "var(--text-tertiary)", marginBottom: 2, textTransform: "uppercase", letterSpacing: "0.06em" }}>
        {label}
      </div>
      <div style={{
        fontSize: "var(--text-sm)",
        color: "var(--text-primary)",
        fontFamily: mono ? "var(--font-mono)" : undefined,
        wordBreak: "break-all",
      }}>
        {value}
      </div>
    </div>
  );
}

function eventTypeColor(type: string): string {
  const map: Record<string, string> = {
    RequestCreated: "#3b82f6",
    StatusTransition: "#3cffb4",
    SpendHoldReserved: "#f59e0b",
    SpendHoldReleased: "#22c55e",
    ExecutionMetadataUpdated: "#8b5cf6",
    TransitionRejected: "#ef4444",
    ReplayRejected: "#ef4444",
    AuthorizationRejected: "#ef4444",
  };
  return map[type] ?? "#71717a";
}

function formatEventType(type: string): string {
  return type.replace(/([A-Z])/g, " $1").trim();
}
