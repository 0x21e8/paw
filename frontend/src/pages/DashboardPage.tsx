import React, { useEffect, useState } from "react";
import { useWallet } from "../lib/AuthContext";
import { copyToClipboard, formatNs, truncate } from "../lib/format";
import { IconCopy, IconWallet } from "../components/Icons";
import { Link } from "react-router-dom";

export function DashboardPage() {
  const { call, principal, selectedWallet, wallets } = useWallet();
  const [stats, setStats] = useState({
    wallets: 0,
    policies: 0,
    pendingApprovals: 0,
  });
  const [recentRequests, setRecentRequests] = useState<any[]>([]);
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    loadDashboardData();
  }, [call, wallets.length]);

  async function loadDashboardData() {
    try {
      const [policiesRes, approvalsRes] = await Promise.allSettled([
        call("list_policies", [], [{ limit: [1n], offset: [] }]),
        call("list_pending_approvals", [{ limit: [5n], offset: [] }]),
      ]);

      setStats({
        wallets: wallets.length,
        policies:
          policiesRes.status === "fulfilled"
            ? Number(policiesRes.value.total)
            : 0,
        pendingApprovals:
          approvalsRes.status === "fulfilled"
            ? Number(approvalsRes.value.total)
            : 0,
      });

      if (approvalsRes.status === "fulfilled") {
        setRecentRequests(approvalsRes.value.items.slice(0, 5));
      }
    } catch (e) {
      // Backend not yet deployed — show empty state
      console.warn("Could not load dashboard data:", e);
    }
  }

  async function handleCopy(text: string) {
    const ok = await copyToClipboard(text);
    if (ok) {
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    }
  }

  return (
    <div>
      <div className="page-header animate-in">
        <h1>Dashboard</h1>
        <p>Overview of your agent wallet</p>
      </div>

      {/* Wallet address card */}
      <div className="card animate-in stagger-1" style={{ marginBottom: "var(--space-6)" }}>
        <div className="card-body" style={{ display: "flex", alignItems: "center", gap: "var(--space-4)" }}>
          <div style={{
            width: 40,
            height: 40,
            borderRadius: "var(--radius-md)",
            background: "var(--accent-dim)",
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            flexShrink: 0,
          }}>
            <IconWallet style={{ width: 20, height: 20, color: "var(--accent)" }} />
          </div>
          <div style={{ flex: 1, minWidth: 0 }}>
            <div style={{ fontSize: "var(--text-xs)", color: "var(--text-tertiary)", marginBottom: 4, textTransform: "uppercase", letterSpacing: "0.06em", fontWeight: 500 }}>
              Active Wallet
            </div>
            {selectedWallet ? (
              <div style={{ display: "grid", gap: "var(--space-1)" }}>
                <div style={{ fontWeight: 500 }}>{selectedWallet.label}</div>
                <code className="mono">{selectedWallet.wallet_id}</code>
                <code className="mono">{selectedWallet.evm_address}</code>
              </div>
            ) : (
              <div style={{ color: "var(--text-tertiary)" }}>No wallet selected</div>
            )}
          </div>
          <div style={{ minWidth: 280 }}>
            <div style={{ fontSize: "var(--text-xs)", color: "var(--text-tertiary)", marginBottom: 4, textTransform: "uppercase", letterSpacing: "0.06em", fontWeight: 500 }}>
              Principal
            </div>
            <div style={{ display: "flex", alignItems: "center", gap: "var(--space-3)" }}>
              <code className="mono" style={{ fontSize: "var(--text-sm)", color: "var(--text-primary)" }}>
                {principal ?? "—"}
              </code>
              {principal && (
                <button
                  className="btn btn-ghost btn-icon btn-sm"
                  onClick={() => handleCopy(principal)}
                  title="Copy principal"
                >
                  <IconCopy style={{ width: 14, height: 14 }} />
                </button>
              )}
              {copied && (
                <span style={{ fontSize: "var(--text-xs)", color: "var(--accent)" }}>
                  Copied
                </span>
              )}
            </div>
          </div>
        </div>
      </div>

      {/* Stats grid */}
      <div className="stat-grid" style={{ marginBottom: "var(--space-6)" }}>
        <div className="stat-card animate-in stagger-2">
          <div className="stat-label">Wallets</div>
          <div className="stat-value">{stats.wallets}</div>
        </div>
        <div className="stat-card animate-in stagger-3">
          <div className="stat-label">Policies</div>
          <div className="stat-value">{stats.policies}</div>
        </div>
        <div className="stat-card animate-in stagger-4">
          <div className="stat-label">Pending Approvals</div>
          <div className="stat-value" style={{ color: stats.pendingApprovals > 0 ? "var(--warning)" : undefined }}>
            {stats.pendingApprovals}
          </div>
          {stats.pendingApprovals > 0 && (
            <Link to="/approvals" style={{ fontSize: "var(--text-xs)" }}>
              Review now &rarr;
            </Link>
          )}
        </div>
      </div>

      {/* Recent pending approvals */}
      <div className="card animate-in stagger-5">
        <div className="card-header">
          <h2>Pending Approvals</h2>
          <Link to="/approvals" className="btn btn-ghost btn-sm">
            View all
          </Link>
        </div>
        {recentRequests.length === 0 ? (
          <div className="empty-state">
            <p>No pending approvals</p>
          </div>
        ) : (
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Request ID</th>
                  <th>Agent</th>
                  <th>Created</th>
                </tr>
              </thead>
              <tbody>
                {recentRequests.map((item: any) => (
                  <tr key={item.request_id}>
                    <td>
                      <code className="mono">{truncate(item.request_id, 8, 6)}</code>
                    </td>
                    <td>
                      <code className="mono">{truncate(item.agent_principal.toText?.() ?? item.agent_principal, 6, 4)}</code>
                    </td>
                    <td style={{ color: "var(--text-tertiary)" }}>
                      {formatNs(item.created_at_ns)}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>
    </div>
  );
}
