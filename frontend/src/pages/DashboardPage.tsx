import React, { useEffect, useRef, useState } from "react";
import { Link, useNavigate } from "react-router-dom";
import { IconCopy, IconWallet } from "../components/Icons";
import { useWallet } from "../lib/AuthContext";
import { copyToClipboard, truncate } from "../lib/format";
import {
  extractUsdPortfolioTotal,
  formatUsd,
  networkLabel,
} from "../lib/alchemyPortfolio";

const DEFAULT_ALCHEMY_NETWORK = "base-mainnet";

type BalanceState =
  | {
      status: "idle" | "loading" | "ready" | "missing-key";
      totalUsd: number;
      chainName: string;
      message: string | null;
    }
  | {
      status: "error";
      totalUsd: number;
      chainName: string;
      message: string;
    };

function hasAgentPrincipal(value: any): boolean {
  if (Array.isArray(value)) {
    return value.length > 0 && value[0] != null;
  }
  return value != null;
}

export function DashboardPage() {
  const { call, selectedWallet } = useWallet();
  const navigate = useNavigate();
  const alchemyApiKey =
    (import.meta.env.VITE_ALCHEMY_API_KEY as string | undefined)?.trim() ?? "";
  const alchemyNetwork =
    (
      (import.meta.env.VITE_ALCHEMY_NETWORK as string | undefined)?.trim() ||
      DEFAULT_ALCHEMY_NETWORK
    ).toLowerCase();

  const [copyState, setCopyState] = useState<"idle" | "success" | "error">(
    "idle"
  );
  const [balance, setBalance] = useState<BalanceState>({
    status: "idle",
    totalUsd: 0,
    chainName: networkLabel(alchemyNetwork),
    message: null,
  });
  const [openApprovals, setOpenApprovals] = useState<{
    status: "loading" | "ready" | "error";
    total: number;
  }>({
    status: "loading",
    total: 0,
  });
  const copyResetTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (copyResetTimerRef.current !== null) {
        window.clearTimeout(copyResetTimerRef.current);
      }
    };
  }, []);

  useEffect(() => {
    let cancelled = false;
    const loadOpenApprovals = async () => {
      setOpenApprovals((current) => ({ ...current, status: "loading" }));
      try {
        const response = await call<{ total: bigint }>("list_pending_approvals", [
          { limit: [1n], offset: [] },
        ]);
        if (cancelled) return;
        setOpenApprovals({
          status: "ready",
          total: Number(response.total ?? 0n),
        });
      } catch {
        if (cancelled) return;
        setOpenApprovals({
          status: "error",
          total: 0,
        });
      }
    };
    void loadOpenApprovals();
    return () => {
      cancelled = true;
    };
  }, [call, selectedWallet?.wallet_id]);

  useEffect(() => {
    const evmAddress = selectedWallet?.evm_address;
    const fallbackChainName = networkLabel(alchemyNetwork);

    if (!evmAddress) {
      setBalance({
        status: "idle",
        totalUsd: 0,
        chainName: fallbackChainName,
        message: "Select a wallet to view balances.",
      });
      return;
    }

    if (!alchemyApiKey) {
      setBalance({
        status: "missing-key",
        totalUsd: 0,
        chainName: fallbackChainName,
        message: "Balance data unavailable.",
      });
      return;
    }

    const abortController = new AbortController();

    setBalance({
      status: "loading",
      totalUsd: 0,
      chainName: fallbackChainName,
      message: "Loading live balance...",
    });

    const loadPortfolio = async () => {
      try {
        const response = await fetch(
          `https://api.g.alchemy.com/data/v1/${alchemyApiKey}/assets/tokens/by-address`,
          {
            method: "POST",
            headers: {
              Accept: "application/json",
              "Content-Type": "application/json",
            },
            body: JSON.stringify({
              addresses: [
                {
                  address: evmAddress,
                  networks: [alchemyNetwork],
                },
              ],
              withPrices: true,
            }),
            signal: abortController.signal,
          }
        );

        if (!response.ok) {
          throw new Error(`Alchemy request failed (${response.status})`);
        }

        const payload = await response.json();
        const { totalUsd, detectedNetwork } = extractUsdPortfolioTotal(payload);
        setBalance({
          status: "ready",
          totalUsd,
          chainName: networkLabel(detectedNetwork ?? alchemyNetwork),
          message: null,
        });
      } catch (error) {
        if (abortController.signal.aborted) return;
        setBalance({
          status: "error",
          totalUsd: 0,
          chainName: fallbackChainName,
          message:
            error instanceof Error
              ? `Balance unavailable (${error.message}).`
              : "Balance data unavailable.",
        });
      }
    };

    void loadPortfolio();

    return () => {
      abortController.abort();
    };
  }, [
    alchemyApiKey,
    alchemyNetwork,
    selectedWallet?.evm_address,
    selectedWallet?.wallet_id,
  ]);

  const handleCopyAddress = async () => {
    if (!selectedWallet?.evm_address) return;
    const copied = await copyToClipboard(selectedWallet.evm_address);
    setCopyState(copied ? "success" : "error");

    if (copyResetTimerRef.current !== null) {
      window.clearTimeout(copyResetTimerRef.current);
    }
    copyResetTimerRef.current = window.setTimeout(() => {
      setCopyState("idle");
    }, 1800);
  };

  const openCreateInvitation = () => {
    if (!selectedWallet) return;
    const walletId = encodeURIComponent(selectedWallet.wallet_id);
    navigate(`/wallets?openInviteFor=${walletId}`);
  };

  return (
    <div>
      <div className="page-header animate-in">
        <h1>Dashboard</h1>
        <p>Overview of your active wallet.</p>
      </div>

      <div className="card animate-in stagger-1">
        <div className="card-body" style={{ display: "grid", gap: "var(--space-6)" }}>
          <div
            style={{
              display: "flex",
              alignItems: "flex-start",
              justifyContent: "space-between",
              flexWrap: "wrap",
              gap: "var(--space-4)",
            }}
          >
            <div style={{ display: "flex", alignItems: "center", gap: "var(--space-4)" }}>
              <div
                style={{
                  width: 40,
                  height: 40,
                  borderRadius: "var(--radius-md)",
                  background: "var(--accent-dim)",
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "center",
                  flexShrink: 0,
                }}
              >
                <IconWallet style={{ width: 20, height: 20, color: "var(--accent)" }} />
              </div>
              <div style={{ minWidth: 0 }}>
                <div
                  style={{
                    fontSize: "var(--text-xs)",
                    color: "var(--text-tertiary)",
                    marginBottom: 4,
                    textTransform: "uppercase",
                    letterSpacing: "0.06em",
                    fontWeight: 500,
                  }}
                >
                  Active Wallet
                </div>
                <div style={{ fontSize: "var(--text-lg)", fontWeight: 600 }}>
                  {selectedWallet?.label ?? "No wallet selected"}
                </div>
                {selectedWallet && (
                  <div
                    style={{
                      marginTop: "var(--space-1)",
                      fontSize: "var(--text-xs)",
                      color: "var(--text-tertiary)",
                      fontFamily: "var(--font-mono)",
                    }}
                  >
                    Wallet ID: {truncate(selectedWallet.wallet_id, 10, 8)}
                  </div>
                )}
              </div>
            </div>
            <span className="badge badge-info">{balance.chainName}</span>
          </div>

          {selectedWallet ? (
            <div
              style={{
                display: "grid",
                gridTemplateColumns: "repeat(auto-fit, minmax(220px, 1fr))",
                gap: "var(--space-5)",
                alignItems: "end",
              }}
            >
              <div>
                <div
                  style={{
                    fontSize: "var(--text-xs)",
                    color: "var(--text-tertiary)",
                    textTransform: "uppercase",
                    letterSpacing: "0.06em",
                    fontWeight: 500,
                    marginBottom: "var(--space-2)",
                  }}
                >
                  Portfolio Value (USD)
                </div>
                <div
                  style={{
                    fontFamily: "var(--font-mono)",
                    fontSize: "var(--text-3xl)",
                    lineHeight: 1.15,
                    letterSpacing: "-0.02em",
                  }}
                >
                  {balance.status === "ready" ? formatUsd(balance.totalUsd) : "—"}
                </div>
                <div
                  style={{
                    marginTop: "var(--space-2)",
                    color: "var(--text-tertiary)",
                    fontSize: "var(--text-xs)",
                  }}
                >
                  {balance.status === "ready" && balance.totalUsd === 0
                    ? "No priced assets were found for this address."
                    : balance.message ?? "Live balance from Alchemy portfolio data."}
                </div>
              </div>

              <div style={{ justifySelf: "start" }}>
                <div
                  style={{
                    fontSize: "var(--text-xs)",
                    color: "var(--text-tertiary)",
                    textTransform: "uppercase",
                    letterSpacing: "0.06em",
                    fontWeight: 500,
                    marginBottom: "var(--space-2)",
                  }}
                >
                  Address
                </div>
                <div style={{ display: "flex", alignItems: "center", gap: "var(--space-3)", flexWrap: "wrap" }}>
                  <code className="mono">{truncate(selectedWallet.evm_address, 8, 6)}</code>
                  <button
                    className="btn btn-ghost btn-icon btn-sm"
                    onClick={() => void handleCopyAddress()}
                    aria-label="Copy full wallet address"
                    title="Copy full wallet address"
                  >
                    <IconCopy style={{ width: 14, height: 14 }} />
                  </button>
                </div>
                <div
                  aria-live="polite"
                  style={{
                    minHeight: 18,
                    marginTop: "var(--space-1)",
                    fontSize: "var(--text-xs)",
                    color:
                      copyState === "success"
                        ? "var(--accent)"
                        : copyState === "error"
                          ? "var(--danger)"
                          : "var(--text-tertiary)",
                  }}
                >
                  {copyState === "success"
                    ? "Address copied."
                    : copyState === "error"
                      ? "Copy failed."
                      : ""}
                </div>
              </div>
            </div>
          ) : (
            <div className="empty-state" style={{ padding: "var(--space-8) var(--space-4)" }}>
              <p>Select or create a wallet to view dashboard details.</p>
            </div>
          )}

          {selectedWallet && (
            <div
              style={{
                border: "1px solid var(--border-subtle)",
                borderRadius: "var(--radius-md)",
                padding: "var(--space-4)",
                background: "var(--bg-root)",
              }}
            >
              <div
                style={{
                  fontSize: "var(--text-xs)",
                  color: "var(--text-tertiary)",
                  marginBottom: "var(--space-2)",
                  fontWeight: 500,
                }}
              >
                Agent
              </div>
              {hasAgentPrincipal(selectedWallet.agent_principal) ? (
                <div
                  style={{
                    display: "inline-flex",
                    alignItems: "center",
                    gap: "var(--space-2)",
                    padding: "6px 10px",
                    borderRadius: 999,
                    background: "var(--accent-dim)",
                    color: "var(--accent)",
                    fontSize: "var(--text-sm)",
                    fontWeight: 500,
                  }}
                >
                  <span className="status-dot active" />
                  Agent connected
                </div>
              ) : (
                <div style={{ display: "flex", alignItems: "center", gap: "var(--space-3)", flexWrap: "wrap" }}>
                  <span className="badge badge-neutral">No active agent</span>
                  <button className="btn btn-primary btn-sm" onClick={openCreateInvitation}>
                    Create Agent Invitation
                  </button>
                </div>
              )}
            </div>
          )}
        </div>
      </div>

      <div className="stat-grid" style={{ marginTop: "var(--space-6)" }}>
        <div className="stat-card animate-in stagger-2">
          <div className="stat-label">Open Approvals</div>
          <div
            className="stat-value"
            style={{
              color:
                openApprovals.status === "ready" && openApprovals.total > 0
                  ? "var(--warning)"
                  : undefined,
            }}
          >
            {openApprovals.status === "ready"
              ? openApprovals.total
              : openApprovals.status === "error"
                ? "—"
                : "..."}
          </div>
          {openApprovals.status === "ready" && openApprovals.total > 0 && (
            <Link to="/approvals" style={{ fontSize: "var(--text-xs)" }}>
              Review now &rarr;
            </Link>
          )}
        </div>
      </div>
    </div>
  );
}
