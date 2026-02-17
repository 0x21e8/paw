import React, { useCallback, useEffect, useMemo, useState } from "react";
import { Principal } from "@icp-sdk/core/principal";
import { useSearchParams } from "react-router-dom";
import { IconCheck, IconCopy, IconPlus, IconWallet } from "../components/Icons";
import { useWallet } from "../lib/AuthContext";
import { BACKEND_CANISTER_ID } from "../lib/config";
import { formatNs, truncate } from "../lib/format";

function principalText(value: any): string {
  return value?.toText?.() ?? String(value);
}

function optionValue<T>(value: [] | [T] | T | null | undefined): T | null {
  if (Array.isArray(value)) {
    return value.length > 0 ? (value[0] as T) : null;
  }
  return (value as T) ?? null;
}

export function WalletsPage() {
  const [searchParams, setSearchParams] = useSearchParams();
  const { call, refreshWallets, selectedWalletId, setSelectedWalletId, wallets } = useWallet();
  const [showCreate, setShowCreate] = useState(false);
  const [inviteWalletId, setInviteWalletId] = useState<string | null>(null);
  const [invites, setInvites] = useState<any[]>([]);
  const [invitesLoading, setInvitesLoading] = useState(false);
  const [invitesError, setInvitesError] = useState<string | null>(null);
  const [revokeInviteId, setRevokeInviteId] = useState<string | null>(null);

  const loadMyInvites = useCallback(async () => {
    setInvitesLoading(true);
    setInvitesError(null);
    try {
      const response = await call<{ items: any[] }>("list_my_agent_invites", [], []);
      setInvites(response.items ?? []);
    } catch (error) {
      setInvitesError(error instanceof Error ? error.message : "Failed to load invites");
      setInvites([]);
    } finally {
      setInvitesLoading(false);
    }
  }, [call]);

  useEffect(() => {
    void loadMyInvites();
  }, [loadMyInvites]);

  useEffect(() => {
    const openInviteWalletId = searchParams.get("openInviteFor");
    if (!openInviteWalletId) return;
    if (!wallets.some((wallet) => wallet.wallet_id === openInviteWalletId)) return;

    setInviteWalletId(openInviteWalletId);

    const nextParams = new URLSearchParams(searchParams);
    nextParams.delete("openInviteFor");
    setSearchParams(nextParams, { replace: true });
  }, [searchParams, setSearchParams, wallets]);

  const revokeInvite = async (inviteId: string) => {
    setRevokeInviteId(inviteId);
    setInvitesError(null);
    try {
      await call("revoke_agent_invite", inviteId);
      await loadMyInvites();
    } catch (error) {
      setInvitesError(error instanceof Error ? error.message : "Failed to revoke invite");
    } finally {
      setRevokeInviteId(null);
    }
  };

  return (
    <div>
      <div className="page-header animate-in">
        <h1>Wallets</h1>
        <p>Create and manage wallets owned by your principal.</p>
      </div>

      <div style={{ marginBottom: "var(--space-5)", display: "flex", justifyContent: "flex-end", gap: "var(--space-3)" }}>
        <button
          className="btn btn-secondary animate-in stagger-1"
          onClick={() => setInviteWalletId(selectedWalletId ?? wallets[0]?.wallet_id ?? null)}
          disabled={wallets.length === 0}
        >
          <IconPlus style={{ width: 14, height: 14 }} />
          Create Invitation
        </button>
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
                        <code className="mono">
                          {wallet.agent_principal
                            ? truncate(principalText(wallet.agent_principal), 10, 6)
                            : "Unlinked"}
                        </code>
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
                        <div style={{ display: "flex", gap: "var(--space-2)", justifyContent: "flex-end" }}>
                          {!wallet.agent_principal && (
                            <button
                              className="btn btn-sm btn-ghost"
                              onClick={() => setInviteWalletId(wallet.wallet_id)}
                            >
                              Invite Agent
                            </button>
                          )}
                          <button
                            className={`btn btn-sm ${isSelected ? "btn-secondary" : "btn-ghost"}`}
                            onClick={() => setSelectedWalletId(wallet.wallet_id)}
                          >
                            {isSelected ? "Selected" : "Select"}
                          </button>
                        </div>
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
            await loadMyInvites();
          }}
        />
      )}
      {inviteWalletId && (
        <CreateAgentInviteDialog
          walletId={inviteWalletId}
          walletLabel={wallets.find((wallet: any) => wallet.wallet_id === inviteWalletId)?.label ?? "Wallet"}
          call={call}
          onClose={() => setInviteWalletId(null)}
          onCreated={async () => {
            await refreshWallets();
            await loadMyInvites();
          }}
        />
      )}

      <div className="card animate-in stagger-3" style={{ marginTop: "var(--space-6)" }}>
        <div className="card-header">
          <h2>Agent Invites</h2>
          <button className="btn btn-ghost btn-sm" onClick={() => void loadMyInvites()} disabled={invitesLoading}>
            Refresh
          </button>
        </div>
        {invitesLoading ? (
          <div className="card-body">
            <div className="skeleton" style={{ height: 44, marginBottom: 8 }} />
            <div className="skeleton" style={{ height: 44, marginBottom: 8 }} />
          </div>
        ) : invitesError ? (
          <div className="card-body" style={{ color: "var(--danger)" }}>
            {invitesError}
          </div>
        ) : invites.length === 0 ? (
          <div className="empty-state">
            <p>No invites created yet.</p>
          </div>
        ) : (
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Invite</th>
                  <th>Wallet</th>
                  <th>Status</th>
                  <th>Expected Principal</th>
                  <th>Expires</th>
                  <th></th>
                </tr>
              </thead>
              <tbody>
                {invites.map((invite) => {
                  const walletId = optionValue<string>(invite.wallet_id);
                  const expectedPrincipal = optionValue<any>(invite.expected_principal);
                  const statusKey = Object.keys(invite.status)[0];
                  return (
                    <tr key={invite.invite_id}>
                      <td>
                        <code className="mono">{truncate(invite.invite_id, 8, 6)}</code>
                      </td>
                      <td>
                        <code className="mono">{walletId ? truncate(walletId, 8, 6) : "Global"}</code>
                      </td>
                      <td>
                        <span className={`badge ${statusKey === "Pending" ? "badge-info" : "badge-neutral"}`}>
                          {statusKey}
                        </span>
                      </td>
                      <td>
                        <code className="mono">
                          {expectedPrincipal ? truncate(principalText(expectedPrincipal), 10, 6) : "—"}
                        </code>
                      </td>
                      <td style={{ color: "var(--text-tertiary)" }}>{formatNs(invite.expires_at_ns)}</td>
                      <td style={{ textAlign: "right" }}>
                        {statusKey === "Pending" ? (
                          <button
                            className="btn btn-ghost btn-sm"
                            onClick={() => void revokeInvite(invite.invite_id)}
                            disabled={revokeInviteId === invite.invite_id}
                          >
                            {revokeInviteId === invite.invite_id ? "Revoking..." : "Revoke"}
                          </button>
                        ) : (
                          <span style={{ color: "var(--text-tertiary)", fontSize: "var(--text-xs)" }}>—</span>
                        )}
                      </td>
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

function CreateWalletDialog({
  call,
  onClose,
  onCreated,
}: {
  call: <T = any>(method: string, ...args: any[]) => Promise<T>;
  onClose: () => void;
  onCreated: () => Promise<void>;
}) {
  const [label, setLabel] = useState("");
  const [metadata, setMetadata] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const handleSubmit = async (event: React.FormEvent) => {
    event.preventDefault();
    setSubmitting(true);
    setError(null);

    try {
      await call("create_wallet", {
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

function CreateAgentInviteDialog({
  walletId,
  walletLabel,
  call,
  onClose,
  onCreated,
}: {
  walletId: string;
  walletLabel: string;
  call: <T = any>(method: string, ...args: any[]) => Promise<T>;
  onClose: () => void;
  onCreated: () => Promise<void>;
}) {
  const [expectedPrincipal, setExpectedPrincipal] = useState("");
  const [label, setLabel] = useState("");
  const [metadata, setMetadata] = useState("");
  const [policyBinding, setPolicyBinding] = useState("");
  const [expiresAtNs, setExpiresAtNs] = useState(() => String((Date.now() + 7 * 24 * 3600 * 1000) * 1_000_000));
  const [created, setCreated] = useState<{ invite_id: string; invite_secret: string } | null>(null);
  const [copied, setCopied] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const invitation = useMemo(() => {
    if (!created) return "";
    return `agentwallet://invite?canister_id=${encodeURIComponent(BACKEND_CANISTER_ID)}&invite_id=${encodeURIComponent(created.invite_id)}&invite_secret=${encodeURIComponent(created.invite_secret)}`;
  }, [created]);

  const handleSubmit = async (event: React.FormEvent) => {
    event.preventDefault();
    setSubmitting(true);
    setError(null);
    try {
      const expected = expectedPrincipal.trim()
        ? [Principal.fromText(expectedPrincipal.trim())]
        : [];
      const response = await call<{ invite_id: string; invite_secret: string }>("create_agent_invite", {
        wallet_id: [walletId],
        expected_principal: expected,
        label: label.trim() ? [label.trim()] : [],
        metadata: metadata.trim() ? [metadata.trim()] : [],
        policy_binding: policyBinding.trim() ? [policyBinding.trim()] : [],
        expires_at_ns: BigInt(expiresAtNs.trim()),
      });
      setCreated(response);
      setCopied(false);
      await onCreated();
    } catch (submitError) {
      setError(submitError instanceof Error ? submitError.message : "Failed to create invite");
    } finally {
      setSubmitting(false);
    }
  };

  const copySecret = async () => {
    if (!invitation) return;
    await navigator.clipboard.writeText(invitation);
    setCopied(true);
  };

  return (
    <div className="dialog-backdrop" onClick={(event) => event.target === event.currentTarget && onClose()}>
      <div className="dialog">
        <div className="dialog-header">
          <h3>Create Invitation</h3>
        </div>
        <form onSubmit={handleSubmit}>
          {!created ? (
            <div className="dialog-body">
              <div
                style={{
                  background: "var(--bg-root)",
                  border: "1px solid var(--border-subtle)",
                  borderRadius: "var(--radius-md)",
                  padding: "var(--space-3)",
                }}
              >
                <div style={{ color: "var(--text-tertiary)", fontSize: "var(--text-xs)", marginBottom: "var(--space-1)" }}>
                  Target wallet
                </div>
                <code className="mono">{`${walletLabel} (${walletId})`}</code>
              </div>
              <div className="form-group">
                <label className="form-label">Expected Principal (optional)</label>
                <input
                  className="form-input"
                  value={expectedPrincipal}
                  onChange={(event) => setExpectedPrincipal(event.target.value)}
                  placeholder="aaaaa-aa"
                />
              </div>
              <div className="form-group">
                <label className="form-label">Label (optional)</label>
                <input className="form-input" value={label} onChange={(event) => setLabel(event.target.value)} />
              </div>
              <div className="form-group">
                <label className="form-label">Metadata (optional)</label>
                <input className="form-input" value={metadata} onChange={(event) => setMetadata(event.target.value)} />
              </div>
              <div className="form-group">
                <label className="form-label">Policy Binding (optional)</label>
                <input
                  className="form-input"
                  value={policyBinding}
                  onChange={(event) => setPolicyBinding(event.target.value)}
                />
              </div>
              <div className="form-group">
                <label className="form-label">Expires At (ns)</label>
                <input className="form-input" value={expiresAtNs} onChange={(event) => setExpiresAtNs(event.target.value)} required />
              </div>
              {error && <div style={{ color: "var(--danger)", fontSize: "var(--text-sm)" }}>{error}</div>}
            </div>
          ) : (
            <div className="dialog-body">
              <div className="form-group">
                <label className="form-label">Invitation</label>
                <div
                  style={{
                    display: "flex",
                    gap: "var(--space-2)",
                    alignItems: "flex-start",
                    background: "var(--bg-root)",
                    border: "1px solid var(--border-default)",
                    borderRadius: "var(--radius-md)",
                    padding: "var(--space-2)",
                  }}
                >
                  <code
                    className="mono"
                    style={{
                      flex: 1,
                      fontSize: "var(--text-sm)",
                      lineHeight: 1.45,
                      whiteSpace: "normal",
                      overflowWrap: "anywhere",
                      userSelect: "all",
                    }}
                    aria-label="Invitation string"
                  >
                    {invitation}
                  </code>
                  <button
                    type="button"
                    className="btn btn-secondary btn-icon"
                    onClick={() => void copySecret()}
                    aria-label="Copy invitation"
                    title={copied ? "Copied" : "Copy invitation"}
                  >
                    {copied ? <IconCheck style={{ width: 16, height: 16 }} /> : <IconCopy style={{ width: 16, height: 16 }} />}
                  </button>
                </div>
                {copied && (
                  <div style={{ color: "var(--text-tertiary)", fontSize: "var(--text-xs)" }}>
                    Copied to clipboard.
                  </div>
                )}
              </div>
              <div style={{ color: "var(--text-tertiary)", fontSize: "var(--text-xs)" }}>
                Share this string with the bot that should claim this invitation.
              </div>
            </div>
          )}
          <div className="dialog-footer">
            <button type="button" className="btn btn-secondary" onClick={onClose}>Close</button>
            {!created && (
              <button type="submit" className="btn btn-primary" disabled={submitting}>
                {submitting ? "Creating..." : "Create Invitation"}
              </button>
            )}
          </div>
        </form>
      </div>
    </div>
  );
}
