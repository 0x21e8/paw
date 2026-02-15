import React, { useCallback, useEffect, useState } from "react";
import { useWallet } from "../lib/AuthContext";
import { formatNs, statusBadge, statusLabel, truncate } from "../lib/format";

type WalletRequest = {
  id: string;
  wallet_id: string;
  intent: any;
  status: any;
  explanation: string;
  policy_explain: { reason_code: string };
  created_at_ns: bigint;
  updated_at_ns: bigint;
};

export function RequestsPage() {
  const { call, selectedWallet } = useWallet();
  const [requests, setRequests] = useState<WalletRequest[]>([]);
  const [loading, setLoading] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [to, setTo] = useState("0x1111111111111111111111111111111111111111");
  const [amount, setAmount] = useState("10");
  const [explanation, setExplanation] = useState("wallet transfer");
  const [dedupKey, setDedupKey] = useState("");
  const [error, setError] = useState<string | null>(null);

  const loadRequests = useCallback(async () => {
    if (!selectedWallet) {
      setRequests([]);
      return;
    }
    setLoading(true);
    try {
      const response = await call<{ items: WalletRequest[] }>(
        "list_wallet_requests",
        selectedWallet.wallet_id,
        []
      );
      setRequests(response.items ?? []);
    } catch (loadError) {
      setError(loadError instanceof Error ? loadError.message : "Failed to load requests");
      setRequests([]);
    } finally {
      setLoading(false);
    }
  }, [call, selectedWallet]);

  useEffect(() => {
    loadRequests();
  }, [loadRequests]);

  const submitRequest = async (event: React.FormEvent) => {
    event.preventDefault();
    if (!selectedWallet) {
      setError("Select a wallet first.");
      return;
    }

    setSubmitting(true);
    setError(null);
    try {
      await call("submit_agent_wallet_request", {
        wallet_id: selectedWallet.wallet_id,
        intent: {
          method: "eth_sendTransaction",
          chain_id: 8453,
          evm: {
            Transfer: {
              token: [],
              to: to.trim(),
              amount: amount.trim(),
            },
          },
        },
        explanation: explanation.trim(),
        dedup_key: dedupKey.trim() ? [dedupKey.trim()] : [],
      });

      setDedupKey("");
      await loadRequests();
    } catch (submitError) {
      setError(submitError instanceof Error ? submitError.message : "Request submission failed");
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div>
      <div className="page-header animate-in">
        <h1>Requests</h1>
        <p>Submit and inspect requests for the currently selected wallet.</p>
      </div>

      <div className="card animate-in stagger-1" style={{ marginBottom: "var(--space-6)" }}>
        <div className="card-header">
          <h2>Submit Request</h2>
          <span className="badge badge-info">
            {selectedWallet ? selectedWallet.label : "No Wallet Selected"}
          </span>
        </div>
        <form onSubmit={submitRequest}>
          <div className="card-body" style={{ display: "grid", gap: "var(--space-4)" }}>
            <div className="form-group">
              <label className="form-label">Wallet</label>
              <code className="form-input" style={{ cursor: "default" }}>
                {selectedWallet
                  ? `${selectedWallet.wallet_id} (${selectedWallet.evm_address})`
                  : "Select a wallet from the sidebar"}
              </code>
            </div>
            <div className="form-group">
              <label className="form-label">To</label>
              <input className="form-input" value={to} onChange={(event) => setTo(event.target.value)} required />
            </div>
            <div className="form-group">
              <label className="form-label">Amount</label>
              <input className="form-input" value={amount} onChange={(event) => setAmount(event.target.value)} required />
            </div>
            <div className="form-group">
              <label className="form-label">Explanation</label>
              <input className="form-input" value={explanation} onChange={(event) => setExplanation(event.target.value)} required />
            </div>
            <div className="form-group">
              <label className="form-label">Dedup Key (optional)</label>
              <input className="form-input" value={dedupKey} onChange={(event) => setDedupKey(event.target.value)} />
            </div>
            {error && <div style={{ color: "var(--danger)", fontSize: "var(--text-sm)" }}>{error}</div>}
          </div>
          <div className="card-footer">
            <button type="submit" className="btn btn-primary" disabled={submitting || !selectedWallet}>
              {submitting ? "Submitting..." : "Submit Request"}
            </button>
          </div>
        </form>
      </div>

      <div className="card animate-in stagger-2">
        <div className="card-header">
          <h2>Recent Requests</h2>
          <button className="btn btn-ghost btn-sm" onClick={loadRequests} disabled={loading}>
            Refresh
          </button>
        </div>
        {loading ? (
          <div className="card-body">
            {[1, 2, 3].map((index) => (
              <div key={index} className="skeleton" style={{ height: 44, marginBottom: 8 }} />
            ))}
          </div>
        ) : requests.length === 0 ? (
          <div className="empty-state">
            <p>No requests yet for the selected wallet.</p>
          </div>
        ) : (
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Request</th>
                  <th>Status</th>
                  <th>Method</th>
                  <th>Amount</th>
                  <th>Updated</th>
                </tr>
              </thead>
              <tbody>
                {requests.map((request) => {
                  const transfer = request.intent?.evm?.Transfer;
                  return (
                    <tr key={request.id}>
                      <td>
                        <code className="mono">{truncate(request.id, 8, 6)}</code>
                      </td>
                      <td>
                        <span className={`badge badge-${statusBadge(request.status)}`}>
                          {statusLabel(request.status)}
                        </span>
                      </td>
                      <td>{request.intent?.method ?? "unknown"}</td>
                      <td>
                        <code className="mono">{transfer?.amount ?? "—"}</code>
                      </td>
                      <td style={{ color: "var(--text-tertiary)" }}>{formatNs(request.updated_at_ns)}</td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      </div>
    </div>
  );
}
