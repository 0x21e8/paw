import React, { useState } from "react";
import { Principal } from "@icp-sdk/core/principal";
import { IconPlus, IconWallet } from "../components/Icons";
import { useWallet } from "../lib/AuthContext";
import { formatNs, truncate } from "../lib/format";

function principalText(value: any): string {
  return value?.toText?.() ?? String(value);
}

export function WalletsPage() {
  const { call, refreshWallets, selectedWalletId, setSelectedWalletId, wallets } = useWallet();
  const [showCreate, setShowCreate] = useState(false);

  return (
    <div>
      <div className="page-header animate-in">
        <h1>Wallets</h1>
        <p>Create and manage wallets owned by your principal.</p>
      </div>

      <div style={{ marginBottom: "var(--space-5)", display: "flex", justifyContent: "flex-end" }}>
        <button className="btn btn-primary animate-in stagger-1" onClick={() => setShowCreate(true)}>
          <IconPlus style={{ width: 14, height: 14 }} />
          Create Wallet
        </button>
      </div>

      <div className="card animate-in stagger-2">
        {wallets.length === 0 ? (
          <div className="empty-state">
            <IconWallet style={{ width: 48, height: 48 }} />
            <h3>No wallets yet</h3>
            <p>Create your first wallet to submit requests.</p>
          </div>
        ) : (
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Wallet</th>
                  <th>Agent Principal</th>
                  <th>Address</th>
                  <th>Status</th>
                  <th>Created</th>
                  <th></th>
                </tr>
              </thead>
              <tbody>
                {wallets.map((wallet: any) => {
                  const statusKey = Object.keys(wallet.status)[0];
                  const isSelected = selectedWalletId === wallet.wallet_id;
                  return (
                    <tr key={wallet.wallet_id} style={isSelected ? { background: "var(--accent-dim)" } : undefined}>
                      <td>
                        <div style={{ fontWeight: 500 }}>{wallet.label}</div>
                        <code className="mono">{truncate(wallet.wallet_id, 8, 6)}</code>
                      </td>
                      <td>
                        <code className="mono">{truncate(principalText(wallet.agent_principal), 10, 6)}</code>
                      </td>
                      <td>
                        <code className="mono">{truncate(wallet.evm_address, 10, 8)}</code>
                      </td>
                      <td>
                        <span className={`badge ${statusKey === "Active" ? "badge-accent" : "badge-neutral"}`}>
                          {statusKey}
                        </span>
                      </td>
                      <td style={{ color: "var(--text-tertiary)" }}>{formatNs(wallet.created_at_ns)}</td>
                      <td style={{ textAlign: "right" }}>
                        <button
                          className={`btn btn-sm ${isSelected ? "btn-secondary" : "btn-ghost"}`}
                          onClick={() => setSelectedWalletId(wallet.wallet_id)}
                        >
                          {isSelected ? "Selected" : "Select"}
                        </button>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      </div>

      {showCreate && (
        <CreateWalletDialog
          call={call}
          onClose={() => setShowCreate(false)}
          onCreated={async () => {
            await refreshWallets();
          }}
        />
      )}
    </div>
  );
}

function CreateWalletDialog({
  call,
  onClose,
  onCreated,
}: {
  call: <T = any>(method: string, ...args: any[]) => Promise<T>;
  onClose: () => void;
  onCreated: () => Promise<void>;
}) {
  const [agentPrincipal, setAgentPrincipal] = useState("");
  const [label, setLabel] = useState("");
  const [metadata, setMetadata] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const handleSubmit = async (event: React.FormEvent) => {
    event.preventDefault();
    setSubmitting(true);
    setError(null);

    try {
      const parsedPrincipal = Principal.fromText(agentPrincipal.trim());
      await call("create_wallet", {
        agent_principal: parsedPrincipal,
        label: label.trim(),
        metadata: metadata.trim() ? [metadata.trim()] : [],
      });
      await onCreated();
      onClose();
    } catch (submitError) {
      setError(
        submitError instanceof Error
          ? submitError.message
          : "Failed to create wallet"
      );
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="dialog-backdrop" onClick={(event) => event.target === event.currentTarget && onClose()}>
      <div className="dialog">
        <div className="dialog-header">
          <h3>Create Wallet</h3>
        </div>
        <form onSubmit={handleSubmit}>
          <div className="dialog-body">
            <div className="form-group">
              <label className="form-label">Agent Principal</label>
              <input
                className="form-input"
                value={agentPrincipal}
                onChange={(event) => setAgentPrincipal(event.target.value)}
                placeholder="aaaaa-aa..."
                required
              />
            </div>

            <div className="form-group">
              <label className="form-label">Wallet Label</label>
              <input
                className="form-input"
                value={label}
                onChange={(event) => setLabel(event.target.value)}
                placeholder="Treasury-Prod"
                required
              />
            </div>

            <div className="form-group">
              <label className="form-label">Metadata (optional)</label>
              <input
                className="form-input"
                value={metadata}
                onChange={(event) => setMetadata(event.target.value)}
                placeholder="ops/desk-a"
              />
            </div>

            {error && <div style={{ color: "var(--danger)", fontSize: "var(--text-sm)" }}>{error}</div>}
          </div>
          <div className="dialog-footer">
            <button type="button" className="btn btn-secondary" onClick={onClose}>
              Cancel
            </button>
            <button type="submit" className="btn btn-primary" disabled={submitting}>
              {submitting ? "Creating..." : "Create Wallet"}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
