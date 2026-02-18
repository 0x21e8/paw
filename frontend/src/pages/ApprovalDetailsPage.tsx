import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Link, useParams } from "react-router-dom";
import { IconCopy, IconList } from "../components/Icons";
import { useWallet } from "../lib/AuthContext";
import {
  copyToClipboard,
  formatNs,
  statusBadge,
  statusLabel,
  timeAgo,
  truncate,
} from "../lib/format";
import { ApprovalDecisionButtons } from "./approvals/ApprovalDecisionButtons";
import {
  DEFAULT_PAGE,
  chainName,
  optionValue,
  principalToText,
  reasonExplanation,
  type ApprovalDecision,
  type AuditEvent,
  type GetRequestResponse,
  type GetWalletResponse,
  type WalletRequest,
  variantKey,
} from "./approvals/shared";

type LoadState = "loading" | "ready" | "error";
type CopyState = "idle" | "success" | "error";
type RiskLevel = "Known" | "Unknown" | "Needs review" | "Flagged";

type TokenMetadata = {
  name: string | null;
  symbol: string | null;
  decimals: number | null;
};

type ExplorerContractInfo = {
  summary: string;
  verified: boolean | null;
  contractName: string | null;
};

type ContractInsights = {
  state: "loading" | "ready" | "error";
  targetAddress: string;
  risk: RiskLevel;
  highConfidence: string[];
  mediumConfidence: string[];
  lowerConfidence: string[];
  isUnknownDetails: boolean;
  showRawCalldata: boolean;
  rawCalldata: string | null;
  tokenMetadata: TokenMetadata | null;
  isContract: boolean | null;
  sourceVerified: boolean | null;
  contractName: string | null;
  explorerUrl: string | null;
  explorerName: string | null;
  message?: string;
};

type IntentDetails = {
  kind: "Transfer" | "Approve" | "ContractCall" | "Unknown";
  method: string;
  chainId: string;
  chainLabel: string;
  targetContract: string | null;
  fields: Array<{ label: string; value: string; technical?: boolean }>;
  rawCalldata: string | null;
  amountRaw: string | null;
  amountLabel: string | null;
};

const KNOWN_SIGNATURES: Record<string, string> = {
  "0xa9059cbb": "transfer(address to, uint256 amount)",
  "0x095ea7b3": "approve(address spender, uint256 amount)",
  "0x23b872dd": "transferFrom(address from, address to, uint256 amount)",
  "0x70a08231": "balanceOf(address owner)",
  "0x42842e0e": "safeTransferFrom(address from, address to, uint256 tokenId)",
  "0xb88d4fde": "safeTransferFrom(address from, address to, uint256 tokenId, bytes data)",
  "0xa22cb465": "setApprovalForAll(address operator, bool approved)",
};

const FALLBACK_RPC_URLS: Record<string, string> = {
  "1": "https://cloudflare-eth.com",
  "8453": "https://mainnet.base.org",
};

const ALCHEMY_NETWORKS: Record<string, string> = {
  "1": "eth-mainnet",
  "10": "opt-mainnet",
  "137": "polygon-mainnet",
  "42161": "arb-mainnet",
  "8453": "base-mainnet",
  "11155111": "eth-sepolia",
  "84532": "base-sepolia",
};

const EXPLORER_ADDRESSES: Record<string, { name: string; addressBaseUrl: string }> = {
  "1": { name: "Etherscan", addressBaseUrl: "https://etherscan.io/address/" },
  "10": { name: "Optimistic Etherscan", addressBaseUrl: "https://optimistic.etherscan.io/address/" },
  "56": { name: "BscScan", addressBaseUrl: "https://bscscan.com/address/" },
  "137": { name: "PolygonScan", addressBaseUrl: "https://polygonscan.com/address/" },
  "42161": { name: "Arbiscan", addressBaseUrl: "https://arbiscan.io/address/" },
  "43114": { name: "Snowtrace", addressBaseUrl: "https://snowtrace.io/address/" },
  "8453": { name: "BaseScan", addressBaseUrl: "https://basescan.org/address/" },
  "84532": { name: "BaseScan", addressBaseUrl: "https://sepolia.basescan.org/address/" },
  "11155111": { name: "Sepolia Etherscan", addressBaseUrl: "https://sepolia.etherscan.io/address/" },
};

export function ApprovalDetailsPage() {
  const { call } = useWallet();
  const params = useParams();
  const requestId = useMemo(() => {
    const raw = params.requestId ?? "";
    try {
      return decodeURIComponent(raw);
    } catch {
      return raw;
    }
  }, [params.requestId]);

  const [loadState, setLoadState] = useState<LoadState>("loading");
  const [error, setError] = useState<string | null>(null);
  const [request, setRequest] = useState<WalletRequest | null>(null);
  const [walletAddress, setWalletAddress] = useState<string | null>(null);
  const [walletLabel, setWalletLabel] = useState<string | null>(null);
  const [auditEvents, setAuditEvents] = useState<AuditEvent[]>([]);
  const [auditTotal, setAuditTotal] = useState<number>(0);
  const [actionInFlight, setActionInFlight] = useState(false);
  const [decisionFeedback, setDecisionFeedback] = useState<string>("");

  const loadRequestDetail = useCallback(async () => {
    if (!requestId.trim()) {
      setLoadState("error");
      setError("Missing request ID.");
      return;
    }

    setLoadState("loading");
    setError(null);

    try {
      const response = await call<GetRequestResponse>(
        "get_request",
        requestId,
        DEFAULT_PAGE,
      );
      setRequest(response.request);
      setAuditEvents(response.audit_events ?? []);
      setAuditTotal(Number(response.audit_events_total ?? BigInt(response.audit_events?.length ?? 0)));

      if (response.request?.wallet_id) {
        try {
          const walletResponse = await call<GetWalletResponse>(
            "get_wallet",
            response.request.wallet_id,
          );
          setWalletAddress(walletResponse.wallet?.evm_address ?? null);
          setWalletLabel(walletResponse.wallet?.label ?? null);
        } catch {
          setWalletAddress(null);
          setWalletLabel(null);
        }
      } else {
        setWalletAddress(null);
        setWalletLabel(null);
      }

      setLoadState("ready");
    } catch (loadError) {
      setLoadState("error");
      setError(
        loadError instanceof Error
          ? loadError.message
          : "Could not load approval request.",
      );
      setRequest(null);
      setAuditEvents([]);
      setAuditTotal(0);
      setWalletAddress(null);
      setWalletLabel(null);
    }
  }, [call, requestId]);

  useEffect(() => {
    void loadRequestDetail();
  }, [loadRequestDetail]);

  const handleDecision = useCallback(
    async (targetRequestId: string, decision: ApprovalDecision) => {
      setActionInFlight(true);
      setDecisionFeedback("");
      try {
        await call("submit_request_approval", targetRequestId, { [decision]: null });
        setDecisionFeedback(
          decision === "Approve"
            ? "Request approved."
            : "Request rejected.",
        );
        await loadRequestDetail();
      } catch (decisionError) {
        setDecisionFeedback(
          decisionError instanceof Error
            ? decisionError.message
            : "Could not submit decision.",
        );
      } finally {
        setActionInFlight(false);
      }
    },
    [call, loadRequestDetail],
  );

  const intentDetails = useMemo(() => {
    if (!request) return null;
    return deriveIntentDetails(request);
  }, [request]);

  return (
    <div>
      <div className="page-header animate-in">
        <h1>Approval Details</h1>
        <p>
          Review what this request does, why approval was required, and any contract
          risk signals before you decide.
        </p>
      </div>

      <div style={{ marginBottom: "var(--space-4)", display: "flex", gap: "var(--space-3)", flexWrap: "wrap" }}>
        <Link to="/approvals" className="btn btn-ghost btn-sm">
          Back to Approvals
        </Link>
        <button
          className="btn btn-ghost btn-sm"
          onClick={() => void loadRequestDetail()}
          disabled={loadState === "loading"}
        >
          Refresh
        </button>
      </div>

      {loadState === "loading" && (
        <div className="card animate-in">
          <div className="card-body">
            <div className="skeleton" style={{ height: 72, marginBottom: 10 }} />
            <div className="skeleton" style={{ height: 48, marginBottom: 10 }} />
            <div className="skeleton" style={{ height: 48 }} />
          </div>
        </div>
      )}

      {loadState === "error" && (
        <div className="card animate-in">
          <div className="card-body" style={{ color: "var(--danger)" }}>
            {error ?? "Could not load request."}
          </div>
        </div>
      )}

      {loadState === "ready" && request && intentDetails && (
        <>
          <RequestSummaryCard
            request={request}
            intent={intentDetails}
            walletAddress={walletAddress}
            walletLabel={walletLabel}
            actionInFlight={actionInFlight}
            decisionFeedback={decisionFeedback}
            onDecision={handleDecision}
          />

          <ContractInsightsCard
            chainId={intentDetails.chainId}
            targetAddress={intentDetails.targetContract}
            rawCalldata={intentDetails.rawCalldata}
            amountRaw={intentDetails.amountRaw}
            amountLabel={intentDetails.amountLabel}
          />

          <ExecutionCard request={request} />

          <AuditTimelineDisclosure events={auditEvents} total={auditTotal} />
        </>
      )}
    </div>
  );
}

function RequestSummaryCard({
  request,
  intent,
  walletAddress,
  walletLabel,
  actionInFlight,
  decisionFeedback,
  onDecision,
}: {
  request: WalletRequest;
  intent: IntentDetails;
  walletAddress: string | null;
  walletLabel: string | null;
  actionInFlight: boolean;
  decisionFeedback: string;
  onDecision: (requestId: string, decision: ApprovalDecision) => Promise<void>;
}) {
  const reasonCode = request.policy_explain?.reason_code ?? "";
  const policyDecision = variantKey(request.policy_explain?.decision ?? request.policy_decision);
  const isPendingApproval = variantKey(request.status) === "PendingApproval";

  return (
    <div className="card animate-in stagger-1" style={{ marginBottom: "var(--space-5)" }}>
      <div className="card-header" style={{ alignItems: "flex-start", gap: "var(--space-4)", flexWrap: "wrap" }}>
        <div>
          <h2>Request Summary</h2>
          <p style={{ marginTop: 4, color: "var(--text-tertiary)", fontSize: "var(--text-sm)" }}>
            Primary decision context for approval. Metadata is hidden by default.
          </p>
        </div>
        <span className={`badge badge-${statusBadge(request.status)}`}>
          {statusLabel(request.status)}
        </span>
      </div>

      <div className="card-body approval-detail-grid">
        <LabeledValue
          label="Policy decision"
          value={policyDecision || "—"}
          badge={statusBadge(policyDecision || "neutral")}
        />

        <LabeledValue
          label="Why approval is needed"
          value={reasonExplanation(reasonCode)}
          helperText={reasonCode ? `Reason code: ${reasonCode}` : undefined}
        />

        <LabeledValue label="Method" value={intent.method} mono />
        <LabeledValue label="Network" value={intent.chainLabel} helperText={`Raw chain ID: ${intent.chainId}`} />
        <LabeledValue label="Intent type" value={intent.kind} />

        {intent.fields.map((field) => (
          <LabeledValue
            key={`${field.label}-${field.value}`}
            label={field.label}
            value={field.value}
            mono={Boolean(field.technical)}
            copy={Boolean(field.technical)}
            truncateValue={Boolean(field.technical)}
            copyLabel={`Copy ${field.label}`}
          />
        ))}

        <LabeledValue
          label="User explanation"
          value={request.explanation || "No explanation provided."}
        />
      </div>

      {isPendingApproval && (
        <div className="card-footer" style={{ justifyContent: "space-between", alignItems: "center", flexWrap: "wrap" }}>
          <span style={{ color: "var(--text-tertiary)", fontSize: "var(--text-xs)" }}>
            This request is waiting for your decision.
          </span>
          <ApprovalDecisionButtons
            requestId={request.id}
            disabled={actionInFlight}
            size="md"
            onDecision={onDecision}
          />
        </div>
      )}

      <details className="details-disclosure" style={{ margin: "0 var(--space-6) var(--space-4)" }}>
        <summary>
          <span>Request Metadata</span>
          <span style={{ color: "var(--text-tertiary)", fontSize: "var(--text-xs)" }}>
            IDs, timestamps, wallet, and principals
          </span>
        </summary>
        <div className="approval-detail-grid" style={{ paddingTop: "var(--space-4)" }}>
          <LabeledValue
            label="Request ID"
            helperText="Use this ID for support or audit lookups."
            value={request.id}
            copy
            truncateValue
            mono
            copyLabel="Copy full request ID"
          />
          <LabeledValue
            label="Wallet"
            value={walletLabel ?? request.wallet_id}
            helperText={walletLabel ? `Wallet ID: ${request.wallet_id}` : undefined}
            mono={!walletLabel}
            copy={!walletLabel}
            copyLabel="Copy wallet ID"
            truncateValue={!walletLabel}
          />
          <LabeledValue
            label="Wallet address"
            value={walletAddress ?? "Unavailable"}
            mono
            copy={Boolean(walletAddress)}
            copyLabel="Copy wallet address"
            truncateValue
          />
          <LabeledValue label="Created" value={formatNs(request.created_at_ns)} />
          <LabeledValue label="Last updated" value={formatNs(request.updated_at_ns)} />
          <LabeledValue
            label="Agent principal"
            value={principalToText(request.agent_principal)}
            mono
            copy
            truncateValue
            copyLabel="Copy agent principal"
          />
          <LabeledValue
            label="Submitted by"
            value={principalToText(request.submitted_by)}
            mono
            copy
            truncateValue
            copyLabel="Copy submitted-by principal"
          />
        </div>
      </details>

      <div aria-live="polite" style={{ minHeight: 20, padding: "0 var(--space-6) var(--space-4)", color: decisionFeedback.includes("approved") ? "var(--accent)" : decisionFeedback ? "var(--danger)" : "var(--text-tertiary)", fontSize: "var(--text-xs)" }}>
        {decisionFeedback}
      </div>
    </div>
  );
}

function ExecutionCard({ request }: { request: WalletRequest }) {
  const txHash = optionValue(request.tx_hash);
  const terminalReason = optionValue(request.terminal_reason);
  const terminalBlock = optionValue(request.terminal_block_number);
  const signedTx = optionValue(request.signed_tx);

  return (
    <details className="details-disclosure card animate-in stagger-4" style={{ marginBottom: "var(--space-5)" }}>
      <summary>
        <span>Execution</span>
        <span style={{ color: "var(--text-tertiary)", fontSize: "var(--text-xs)" }}>
          Post-approval and post-signing data
        </span>
      </summary>

      <div className="card-body approval-detail-grid" style={{ paddingTop: "var(--space-2)" }}>
        <LabeledValue
          label="Transaction hash"
          value={txHash ?? "Not available yet"}
          mono
          copy={Boolean(txHash)}
          copyLabel="Copy transaction hash"
          truncateValue
        />
        <LabeledValue label="Terminal reason" value={terminalReason ?? "—"} />
        <LabeledValue
          label="Terminal block number"
          value={terminalBlock != null ? String(terminalBlock) : "—"}
          mono
        />
      </div>

      {signedTx && (
        <details className="details-disclosure" style={{ margin: "0 var(--space-6) var(--space-6)" }}>
          <summary>
            <span>Signed transaction details</span>
            <span style={{ color: "var(--text-tertiary)", fontSize: "var(--text-xs)" }}>
              Advanced network fee fields
            </span>
          </summary>
          <div className="approval-detail-grid" style={{ paddingTop: "var(--space-4)" }}>
            <LabeledValue label="From" value={signedTx.from} mono copy truncateValue copyLabel="Copy from address" />
            <LabeledValue label="Nonce" value={signedTx.nonce} mono />
            <LabeledValue label="Network fee (gas) limit" value={signedTx.gas_limit} mono />
            <LabeledValue label="Max priority fee per gas" value={signedTx.max_priority_fee_per_gas} mono />
            <LabeledValue label="Max fee per gas" value={signedTx.max_fee_per_gas} mono />
            <LabeledValue label="Chain ID" value={String(signedTx.chain_id)} mono />
          </div>
        </details>
      )}
    </details>
  );
}

function ContractInsightsCard({
  chainId,
  targetAddress,
  rawCalldata,
  amountRaw,
  amountLabel,
}: {
  chainId: string;
  targetAddress: string | null;
  rawCalldata: string | null;
  amountRaw: string | null;
  amountLabel: string | null;
}) {
  const cacheRef = useRef<Map<string, ContractInsights>>(new Map());
  const [insights, setInsights] = useState<ContractInsights | null>(null);

  useEffect(() => {
    if (!targetAddress) {
      setInsights({
        state: "ready",
        targetAddress: "",
        risk: "Unknown",
        highConfidence: [],
        mediumConfidence: [],
        lowerConfidence: ["No target contract address was provided in this request."],
        isUnknownDetails: true,
        showRawCalldata: Boolean(rawCalldata),
        rawCalldata,
        tokenMetadata: null,
        isContract: null,
        sourceVerified: null,
        contractName: null,
        explorerUrl: null,
        explorerName: null,
      });
      return;
    }

    const cacheKey = `${chainId}:${targetAddress.toLowerCase()}:${rawCalldata ?? ""}`;
    const cached = cacheRef.current.get(cacheKey);
    if (cached) {
      setInsights(cached);
      return;
    }

    const controller = new AbortController();
    setInsights({
      state: "loading",
      targetAddress,
      risk: "Unknown",
      highConfidence: [],
      mediumConfidence: [],
      lowerConfidence: [],
      isUnknownDetails: true,
      showRawCalldata: Boolean(rawCalldata),
      rawCalldata,
      tokenMetadata: null,
      isContract: null,
      sourceVerified: null,
      contractName: null,
      explorerUrl: null,
      explorerName: null,
    });

    const load = async () => {
      try {
        const result = await fetchContractInsights(
          chainId,
          targetAddress,
          rawCalldata,
          controller.signal,
        );
        cacheRef.current.set(cacheKey, result);
        setInsights(result);
      } catch (error) {
        if (controller.signal.aborted) return;
        setInsights({
          state: "error",
          targetAddress,
          risk: "Unknown",
          highConfidence: [],
          mediumConfidence: [],
          lowerConfidence: [],
          isUnknownDetails: true,
          showRawCalldata: Boolean(rawCalldata),
          rawCalldata,
          tokenMetadata: null,
          isContract: null,
          sourceVerified: null,
          contractName: null,
          explorerUrl: null,
          explorerName: null,
          message:
            error instanceof Error
              ? error.message
              : "Contract insights are unavailable.",
        });
      }
    };

    void load();
    return () => {
      controller.abort();
    };
  }, [chainId, rawCalldata, targetAddress]);

  const badgeTone = riskTone(insights?.risk ?? "Unknown");
  const amountInTokenUnits =
    insights?.tokenMetadata?.decimals != null && amountRaw
      ? formatTokenUnits(
          amountRaw,
          insights.tokenMetadata.decimals,
          insights.tokenMetadata.symbol,
        )
      : null;

  return (
    <div className="card animate-in stagger-2" style={{ marginBottom: "var(--space-5)" }}>
      <div className="card-header" style={{ alignItems: "flex-start", gap: "var(--space-4)", flexWrap: "wrap" }}>
        <div>
          <h2>Contract Insights</h2>
          <p style={{ marginTop: 4, color: "var(--text-tertiary)", fontSize: "var(--text-sm)" }}>
            Contract authenticity and token details, prioritized for approval safety.
          </p>
        </div>
        <span className={`badge badge-${badgeTone}`}>{insights?.risk ?? "Unknown"}</span>
      </div>

      <div className="card-body" style={{ display: "grid", gap: "var(--space-4)" }}>
        <LabeledValue
          label="Target contract"
          value={targetAddress ?? "Unavailable"}
          mono
          copy={Boolean(targetAddress)}
          truncateValue
          copyLabel="Copy target contract address"
        />

        {insights?.state === "loading" && (
          <div>
            <div className="skeleton" style={{ height: 20, marginBottom: 8 }} />
            <div className="skeleton" style={{ height: 20, marginBottom: 8 }} />
            <div className="skeleton" style={{ height: 20 }} />
          </div>
        )}

        {insights?.state === "error" && (
          <p style={{ color: "var(--danger)", fontSize: "var(--text-sm)" }}>
            {insights.message ?? "Contract insights are unavailable."}
          </p>
        )}

        {insights?.state === "ready" && (
          <>
            <div className="approval-detail-grid">
              <LabeledValue
                label="Explorer source verification"
                value={
                  insights.sourceVerified == null
                    ? "Unknown"
                    : insights.sourceVerified
                      ? "Verified"
                      : "Not verified"
                }
              />
              <LabeledValue
                label="Bytecode at address"
                value={
                  insights.isContract == null
                    ? "Unknown"
                    : insights.isContract
                      ? "Contract bytecode found"
                      : "No bytecode found"
                }
              />
              <LabeledValue
                label="Contract name"
                value={insights.contractName ?? "Unavailable"}
              />
              <LabeledValue
                label="Token symbol"
                value={insights.tokenMetadata?.symbol ?? "Unavailable"}
              />
              <LabeledValue
                label="Token decimals"
                value={
                  insights.tokenMetadata?.decimals != null
                    ? String(insights.tokenMetadata.decimals)
                    : "Unavailable"
                }
              />
              <LabeledValue
                label={amountLabel ? `${amountLabel} (token units)` : "Amount (token units)"}
                value={amountInTokenUnits ?? "Unavailable"}
                helperText={
                  amountInTokenUnits && amountRaw
                    ? `Raw on-chain amount: ${amountRaw}`
                    : undefined
                }
              />
            </div>

            {insights.explorerUrl && (
              <div style={{ fontSize: "var(--text-sm)" }}>
                <a href={insights.explorerUrl} target="_blank" rel="noreferrer">
                  Open contract on {insights.explorerName ?? "explorer"}
                </a>
              </div>
            )}

            <InsightGroup title="High confidence" items={insights.highConfidence} />
            <InsightGroup title="Medium confidence" items={insights.mediumConfidence} />
            <InsightGroup title="Lower confidence" items={insights.lowerConfidence} />

            {insights.isUnknownDetails && (
              <div
                style={{
                  border: "1px solid var(--border-default)",
                  borderRadius: "var(--radius-md)",
                  padding: "var(--space-3)",
                  background: "var(--bg-root)",
                  color: "var(--text-tertiary)",
                  fontSize: "var(--text-sm)",
                }}
              >
                Unknown contract details.
              </div>
            )}

            {insights.showRawCalldata && (
              <details className="details-disclosure">
                <summary>
                  <span>Raw calldata</span>
                  <span style={{ color: "var(--text-tertiary)", fontSize: "var(--text-xs)" }}>
                    Technical fallback
                  </span>
                </summary>
                <div style={{ paddingTop: "var(--space-3)" }}>
                  <LabeledValue
                    label="Calldata"
                    value={insights.rawCalldata ?? "—"}
                    mono
                    copy={Boolean(insights.rawCalldata)}
                    truncateValue
                    copyLabel="Copy raw calldata"
                  />
                </div>
              </details>
            )}
          </>
        )}
      </div>
    </div>
  );
}

function InsightGroup({ title, items }: { title: string; items: string[] }) {
  if (items.length === 0) {
    return (
      <div>
        <div style={{ fontSize: "var(--text-xs)", color: "var(--text-tertiary)", marginBottom: 2 }}>
          {title}
        </div>
        <div style={{ color: "var(--text-tertiary)", fontSize: "var(--text-sm)" }}>
          No signals.
        </div>
      </div>
    );
  }

  return (
    <div>
      <div style={{ fontSize: "var(--text-xs)", color: "var(--text-tertiary)", marginBottom: "var(--space-2)" }}>
        {title}
      </div>
      <ul style={{ margin: 0, paddingLeft: "var(--space-4)", display: "grid", gap: "var(--space-1)" }}>
        {items.map((item) => (
          <li key={item} style={{ color: "var(--text-primary)", fontSize: "var(--text-sm)" }}>
            {item}
          </li>
        ))}
      </ul>
    </div>
  );
}

function AuditTimelineDisclosure({ events, total }: { events: AuditEvent[]; total: number }) {
  return (
    <details className="details-disclosure card animate-in stagger-5">
      <summary>
        <span>Audit timeline</span>
        <span style={{ color: "var(--text-tertiary)", fontSize: "var(--text-xs)" }}>
          {total} event{total !== 1 ? "s" : ""}
        </span>
      </summary>

      <div className="card-body" style={{ paddingTop: "var(--space-2)" }}>
        {events.length === 0 ? (
          <div className="empty-state" style={{ padding: "var(--space-6)" }}>
            <IconList style={{ width: 28, height: 28 }} />
            <p>No audit events recorded.</p>
          </div>
        ) : (
          <div style={{ display: "grid", gap: "var(--space-3)" }}>
            {events.map((event, index) => {
              const fromStatus = optionValue(event.from_status);
              const toStatus = optionValue(event.to_status);
              return (
                <div
                  key={`${event.reason_code}-${index}`}
                  style={{
                    border: "1px solid var(--border-subtle)",
                    borderRadius: "var(--radius-md)",
                    padding: "var(--space-3)",
                    background: "var(--bg-root)",
                    display: "grid",
                    gap: "var(--space-2)",
                  }}
                >
                  <div style={{ display: "flex", justifyContent: "space-between", gap: "var(--space-3)", flexWrap: "wrap" }}>
                    <div style={{ fontWeight: 500, fontSize: "var(--text-sm)" }}>
                      {formatEventType(variantKey(event.event_type))}
                    </div>
                    <div style={{ fontSize: "var(--text-xs)", color: "var(--text-tertiary)" }}>
                      {formatNs(event.timestamp_ns)} ({timeAgo(event.timestamp_ns)})
                    </div>
                  </div>

                  {fromStatus && toStatus && (
                    <div style={{ display: "flex", alignItems: "center", gap: "var(--space-2)", flexWrap: "wrap" }}>
                      <span className={`badge badge-${statusBadge(fromStatus)}`}>
                        {statusLabel(fromStatus)}
                      </span>
                      <span style={{ color: "var(--text-tertiary)" }}>&rarr;</span>
                      <span className={`badge badge-${statusBadge(toStatus)}`}>
                        {statusLabel(toStatus)}
                      </span>
                    </div>
                  )}

                  <div style={{ color: "var(--text-tertiary)", fontSize: "var(--text-xs)", display: "grid", gap: 2 }}>
                    <code className="mono">Reason: {event.reason_code}</code>
                    <code className="mono">Actor: {truncate(principalToText(event.actor), 8, 5)}</code>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>
    </details>
  );
}

function LabeledValue({
  label,
  value,
  helperText,
  mono,
  badge,
  copy,
  copyLabel,
  truncateValue,
}: {
  label: string;
  value: string;
  helperText?: string;
  mono?: boolean;
  badge?: string;
  copy?: boolean;
  copyLabel?: string;
  truncateValue?: boolean;
}) {
  const [copyState, setCopyState] = useState<CopyState>("idle");
  const [expanded, setExpanded] = useState(false);
  const resetTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (resetTimerRef.current !== null) {
        window.clearTimeout(resetTimerRef.current);
      }
    };
  }, []);

  const shouldTruncate = truncateValue && value.length > 20;
  const displayValue = shouldTruncate && !expanded ? truncate(value, 10, 8) : value;

  const onCopy = useCallback(async () => {
    const copied = await copyToClipboard(value);
    setCopyState(copied ? "success" : "error");
    if (resetTimerRef.current !== null) {
      window.clearTimeout(resetTimerRef.current);
    }
    resetTimerRef.current = window.setTimeout(() => {
      setCopyState("idle");
    }, 1800);
  }, [value]);

  return (
    <div>
      <div style={{ fontSize: "var(--text-xs)", color: "var(--text-tertiary)", marginBottom: 2, textTransform: "uppercase", letterSpacing: "0.06em" }}>
        {label}
      </div>

      {badge ? (
        <span className={`badge badge-${badge}`}>{value}</span>
      ) : (
        <div style={{ display: "flex", gap: "var(--space-2)", alignItems: "flex-start", flexWrap: "wrap" }}>
          <div
            style={{
              fontSize: "var(--text-sm)",
              color: "var(--text-primary)",
              fontFamily: mono ? "var(--font-mono)" : undefined,
              wordBreak: "break-all",
            }}
            title={shouldTruncate ? value : undefined}
          >
            {displayValue}
          </div>

          {shouldTruncate && (
            <button
              className="btn btn-ghost btn-sm"
              onClick={() => setExpanded((current) => !current)}
              aria-label={expanded ? `Collapse full ${label}` : `Expand full ${label}`}
            >
              {expanded ? "Hide" : "Show"}
            </button>
          )}

          {copy && (
            <button
              className="btn btn-ghost btn-icon btn-sm"
              onClick={() => void onCopy()}
              aria-label={copyLabel ?? `Copy ${label}`}
              title={copyLabel ?? `Copy ${label}`}
            >
              <IconCopy style={{ width: 14, height: 14 }} />
            </button>
          )}
        </div>
      )}

      {helperText && (
        <div style={{ marginTop: 2, color: "var(--text-tertiary)", fontSize: "var(--text-xs)", fontFamily: helperText.includes("Reason code") ? "var(--font-mono)" : undefined }}>
          {helperText}
        </div>
      )}

      <div
        aria-live="polite"
        style={{
          minHeight: 18,
          marginTop: 2,
          fontSize: "var(--text-xs)",
          color:
            copyState === "success"
              ? "var(--accent)"
              : copyState === "error"
                ? "var(--danger)"
                : "transparent",
        }}
      >
        {copyState === "success"
          ? "Copied"
          : copyState === "error"
            ? "Copy failed"
            : ""}
      </div>
    </div>
  );
}

function deriveIntentDetails(request: WalletRequest): IntentDetails {
  const evm = request.intent?.evm ?? {};
  const kind = (Object.keys(evm)[0] ?? "Unknown") as IntentDetails["kind"];
  const payload = (evm as Record<string, unknown>)[kind] as Record<string, unknown> | undefined;

  const chainId = String(request.intent?.chain_id ?? "—");

  if (!payload) {
    return {
      kind: "Unknown",
      method: request.intent?.method ?? "—",
      chainId,
      chainLabel: chainName(chainId),
      targetContract: null,
      fields: [],
      rawCalldata: null,
      amountRaw: null,
      amountLabel: null,
    };
  }

  if (kind === "Transfer") {
    const token = optionValue(payload.token as [] | [string] | string | null | undefined);
    const to = String(payload.to ?? "—");
    const amount = String(payload.amount ?? "—");

    return {
      kind,
      method: request.intent.method,
      chainId,
      chainLabel: chainName(chainId),
      targetContract: token ?? (to.startsWith("0x") ? to : null),
      fields: [
        { label: "Recipient", value: to, technical: true },
        { label: "Token contract", value: token ?? "Native token", technical: Boolean(token) },
        { label: "Transfer amount (token units)", value: amount, technical: true },
      ],
      rawCalldata: null,
      amountRaw: amount,
      amountLabel: "Transfer amount",
    };
  }

  if (kind === "Approve") {
    return {
      kind,
      method: request.intent.method,
      chainId,
      chainLabel: chainName(chainId),
      targetContract: String(payload.token ?? ""),
      fields: [
        { label: "Token contract", value: String(payload.token ?? "—"), technical: true },
        { label: "Spender", value: String(payload.spender ?? "—"), technical: true },
        {
          label: "Allowance amount (raw units)",
          value: String(payload.amount ?? "—"),
          technical: true,
        },
      ],
      rawCalldata: null,
      amountRaw: String(payload.amount ?? ""),
      amountLabel: "Allowance",
    };
  }

  if (kind === "ContractCall") {
    const to = String(payload.to ?? "—");
    const value = optionValue(payload.value as [] | [string] | string | null | undefined);
    const calldata = String(payload.calldata ?? "");

    return {
      kind,
      method: request.intent.method,
      chainId,
      chainLabel: chainName(chainId),
      targetContract: to,
      fields: [
        { label: "Target contract", value: to, technical: true },
        { label: "Native value", value: value ?? "0", technical: true },
      ],
      rawCalldata: calldata || null,
      amountRaw: null,
      amountLabel: null,
    };
  }

  return {
    kind: "Unknown",
    method: request.intent?.method ?? "—",
    chainId,
    chainLabel: chainName(chainId),
    targetContract: null,
    fields: [],
    rawCalldata: null,
    amountRaw: null,
    amountLabel: null,
  };
}

function riskTone(risk: RiskLevel): "accent" | "neutral" | "warning" | "danger" {
  if (risk === "Known") return "accent";
  if (risk === "Flagged") return "danger";
  if (risk === "Needs review") return "warning";
  return "neutral";
}

function formatEventType(type: string): string {
  return type.replace(/([A-Z])/g, " $1").trim() || "Event";
}

async function fetchContractInsights(
  chainId: string,
  targetAddress: string,
  rawCalldata: string | null,
  signal: AbortSignal,
): Promise<ContractInsights> {
  const lowerAddress = targetAddress.toLowerCase();
  const highConfidence: string[] = [];
  const mediumConfidence: string[] = [];
  const lowerConfidence: string[] = [];

  const selector = rawCalldata && rawCalldata.startsWith("0x") && rawCalldata.length >= 10
    ? rawCalldata.slice(0, 10).toLowerCase()
    : null;

  let decodedSignature: string | null = null;
  if (selector) {
    decodedSignature = KNOWN_SIGNATURES[selector] ?? (await lookupFourByte(selector, signal));
    if (decodedSignature) {
      mediumConfidence.push(`Decoded function: ${decodedSignature}`);
    } else {
      mediumConfidence.push(`Function selector ${selector} is not in local or public signature sources.`);
    }
  }

  const rpcUrl = resolveRpcUrl(chainId);
  let isContract: boolean | null = null;
  let tokenMetadata: TokenMetadata | null = null;

  if (rpcUrl) {
    try {
      const code = await rpcCall<string>(rpcUrl, "eth_getCode", [lowerAddress, "latest"], signal);
      isContract = Boolean(code && code !== "0x" && code !== "0x0");
      if (isContract) {
        highConfidence.push("Bytecode found at this address (on-chain contract).");
      } else {
        highConfidence.push("No bytecode found at this address (likely externally owned account).");
      }
    } catch {
      lowerConfidence.push("Could not verify bytecode from RPC endpoint.");
    }

    if (isContract) {
      tokenMetadata = await readErc20Metadata(rpcUrl, lowerAddress, signal);
      if (tokenMetadata) {
        const tokenDetails: string[] = [];
        if (tokenMetadata.name) tokenDetails.push(`name: ${tokenMetadata.name}`);
        if (tokenMetadata.symbol) tokenDetails.push(`symbol: ${tokenMetadata.symbol}`);
        if (tokenMetadata.decimals != null) tokenDetails.push(`decimals: ${tokenMetadata.decimals}`);
        if (tokenDetails.length > 0) {
          highConfidence.push(`Token metadata response (${tokenDetails.join(", ")}).`);
        }
      }
    }
  } else {
    lowerConfidence.push(
      "No RPC endpoint configured for this chain (set VITE_RPC_URL_<CHAIN_ID> or VITE_ALCHEMY_API_KEY).",
    );
  }

  const explorer = await lookupExplorerContract(chainId, lowerAddress, signal);
  if (explorer.summary) {
    lowerConfidence.push(explorer.summary);
  }
  if (explorer.verified === true) {
    highConfidence.push("Explorer reports verified source code.");
  } else if (explorer.verified === false) {
    mediumConfidence.push("Explorer indicates source code is not verified.");
  }
  if (explorer.contractName) {
    mediumConfidence.push(`Explorer contract label: ${explorer.contractName}.`);
  }

  const hasTokenMetadata =
    tokenMetadata != null &&
    (tokenMetadata.name != null ||
      tokenMetadata.symbol != null ||
      tokenMetadata.decimals != null);
  const hasMediumSignal = mediumConfidence.some((item) => item.startsWith("Decoded function"));
  const isFlagged =
    (decodedSignature ?? "").toLowerCase().startsWith("setapprovalforall(") ||
    lowerConfidence.some((item) => /scam|phish|drainer|malicious|fraud/i.test(item));

  let risk: RiskLevel = "Unknown";
  if (isFlagged) {
    risk = "Flagged";
  } else if (isContract && (explorer.verified === true || hasTokenMetadata)) {
    risk = "Known";
  } else if (isContract && (hasMediumSignal || highConfidence.length > 0 || mediumConfidence.length > 0)) {
    risk = "Needs review";
  }

  const isUnknownDetails =
    !hasTokenMetadata &&
    !mediumConfidence.some((item) => item.startsWith("Decoded function")) &&
    explorer.verified !== true;

  return {
    state: "ready",
    targetAddress,
    risk,
    highConfidence,
    mediumConfidence,
    lowerConfidence,
    isUnknownDetails,
    showRawCalldata: Boolean(rawCalldata),
    rawCalldata,
    tokenMetadata,
    isContract,
    sourceVerified: explorer.verified,
    contractName: explorer.contractName,
    explorerUrl: explorerAddressUrl(chainId, lowerAddress),
    explorerName: resolveExplorer(chainId)?.name ?? null,
  };
}

async function lookupFourByte(
  selector: string,
  signal: AbortSignal,
): Promise<string | null> {
  try {
    const response = await fetch(
      `https://www.4byte.directory/api/v1/signatures/?hex_signature=${selector}`,
      { signal },
    );
    if (!response.ok) return null;
    const payload = (await response.json()) as {
      count?: number;
      results?: Array<{ text_signature?: string }>;
    };
    return payload.results?.[0]?.text_signature ?? null;
  } catch {
    return null;
  }
}

async function lookupExplorerContract(
  chainId: string,
  address: string,
  signal: AbortSignal,
): Promise<ExplorerContractInfo> {
  const etherscanApiKey =
    (import.meta.env.VITE_ETHERSCAN_API_KEY as string | undefined)?.trim() ?? "";
  if (!etherscanApiKey) {
    return {
      summary: "Explorer verification unavailable (missing VITE_ETHERSCAN_API_KEY).",
      verified: null,
      contractName: null,
    };
  }

  try {
    const query = new URLSearchParams({
      chainid: chainId,
      module: "contract",
      action: "getsourcecode",
      address,
      apikey: etherscanApiKey,
    });
    const response = await fetch(`https://api.etherscan.io/v2/api?${query.toString()}`, {
      signal,
    });
    if (!response.ok) {
      return {
        summary: "Explorer verification lookup failed.",
        verified: null,
        contractName: null,
      };
    }

    const payload = (await response.json()) as {
      status?: string;
      result?: Array<{ ContractName?: string; SourceCode?: string; ABI?: string }>;
      message?: string;
    };

    const contract = payload.result?.[0];
    if (payload.status === "1" && contract) {
      const name = contract.ContractName?.trim();
      const source = contract.SourceCode?.trim();
      const verified = Boolean(source && source !== "0" && source !== "[]");
      if (name && verified) {
        return {
          summary: `Explorer verified contract: ${name}.`,
          verified: true,
          contractName: name,
        };
      }
      if (name) {
        return {
          summary: `Explorer label: ${name} (source not verified).`,
          verified: false,
          contractName: name,
        };
      }
      if (verified) {
        return {
          summary: "Explorer reports verified source code.",
          verified: true,
          contractName: null,
        };
      }
      return {
        summary: "Explorer has no verified source metadata for this address.",
        verified: false,
        contractName: null,
      };
    }

    if (payload.message) {
      return {
        summary: `Explorer lookup: ${payload.message}.`,
        verified: null,
        contractName: null,
      };
    }
    return {
      summary: "Explorer returned no contract metadata.",
      verified: null,
      contractName: null,
    };
  } catch {
    return {
      summary: "Explorer verification lookup unavailable right now.",
      verified: null,
      contractName: null,
    };
  }
}

function resolveExplorer(chainId: string): { name: string; addressBaseUrl: string } | null {
  return EXPLORER_ADDRESSES[chainId] ?? null;
}

function explorerAddressUrl(chainId: string, address: string): string | null {
  const explorer = resolveExplorer(chainId);
  if (!explorer) return null;
  return `${explorer.addressBaseUrl}${address}`;
}

function resolveRpcUrl(chainId: string): string {
  const env = import.meta.env as unknown as Record<string, string | undefined>;
  const chainRpcKey = `VITE_RPC_URL_${chainId}`;
  const explicitRpc = env[chainRpcKey]?.trim();
  if (explicitRpc) {
    return explicitRpc;
  }

  const alchemyKey =
    (import.meta.env.VITE_ALCHEMY_API_KEY as string | undefined)?.trim() ?? "";
  if (alchemyKey) {
    const network = ALCHEMY_NETWORKS[chainId];
    if (network) {
      return `https://${network}.g.alchemy.com/v2/${alchemyKey}`;
    }
  }

  return FALLBACK_RPC_URLS[chainId] ?? "";
}

async function rpcCall<T>(
  rpcUrl: string,
  method: string,
  params: unknown[],
  signal: AbortSignal,
): Promise<T> {
  const response = await fetch(rpcUrl, {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      Accept: "application/json",
    },
    body: JSON.stringify({
      jsonrpc: "2.0",
      id: 1,
      method,
      params,
    }),
    signal,
  });

  if (!response.ok) {
    throw new Error(`RPC request failed with status ${response.status}`);
  }

  const payload = (await response.json()) as {
    result?: T;
    error?: { message?: string };
  };

  if (payload.error) {
    throw new Error(payload.error.message ?? "RPC error");
  }

  return payload.result as T;
}

async function ethCall(
  rpcUrl: string,
  to: string,
  data: string,
  signal: AbortSignal,
): Promise<string | null> {
  try {
    const result = await rpcCall<string>(
      rpcUrl,
      "eth_call",
      [{ to, data }, "latest"],
      signal,
    );
    if (!result || result === "0x") return null;
    return result;
  } catch {
    return null;
  }
}

async function readErc20Metadata(
  rpcUrl: string,
  address: string,
  signal: AbortSignal,
): Promise<{ name: string | null; symbol: string | null; decimals: number | null } | null> {
  const [nameResult, symbolResult, decimalsResult] = await Promise.all([
    ethCall(rpcUrl, address, "0x06fdde03", signal),
    ethCall(rpcUrl, address, "0x95d89b41", signal),
    ethCall(rpcUrl, address, "0x313ce567", signal),
  ]);

  const name = decodeAbiString(nameResult);
  const symbol = decodeAbiString(symbolResult);
  const decimals = decodeAbiNumber(decimalsResult);

  if (name == null && symbol == null && decimals == null) {
    return null;
  }

  return { name, symbol, decimals };
}

function decodeAbiString(value: string | null): string | null {
  if (!value || !value.startsWith("0x")) return null;
  const hex = value.slice(2);
  if (hex.length === 0) return null;

  if (hex.length >= 128) {
    const lenHex = hex.slice(64, 128);
    const expectedLength = Number.parseInt(lenHex, 16);
    if (Number.isFinite(expectedLength) && expectedLength > 0) {
      const stringHex = hex.slice(128, 128 + expectedLength * 2);
      if (stringHex.length === expectedLength * 2) {
        const decoded = decodeHexUtf8(stringHex);
        if (decoded) return decoded;
      }
    }
  }

  const bytes32Hex = hex.slice(0, 64).replace(/(00)+$/g, "");
  if (bytes32Hex.length > 0) {
    return decodeHexUtf8(bytes32Hex);
  }

  return null;
}

function decodeHexUtf8(hex: string): string | null {
  if (!hex || hex.length % 2 !== 0) return null;
  try {
    const bytes = new Uint8Array(
      hex.match(/.{1,2}/g)?.map((byte) => Number.parseInt(byte, 16)) ?? [],
    );
    const text = new TextDecoder().decode(bytes).replace(/\u0000/g, "").trim();
    return text.length > 0 ? text : null;
  } catch {
    return null;
  }
}

function decodeAbiNumber(value: string | null): number | null {
  if (!value || !value.startsWith("0x")) return null;
  try {
    const parsed = Number.parseInt(value.slice(2), 16);
    return Number.isFinite(parsed) ? parsed : null;
  } catch {
    return null;
  }
}

function formatTokenUnits(rawAmount: string, decimals: number, symbol: string | null): string | null {
  if (!/^\d+$/.test(rawAmount)) return null;
  if (decimals < 0 || decimals > 255) return null;

  try {
    const raw = BigInt(rawAmount);
    const scale = 10n ** BigInt(decimals);
    const whole = raw / scale;
    const remainder = raw % scale;

    if (remainder === 0n) {
      return `${whole.toString()}${symbol ? ` ${symbol}` : ""}`;
    }

    const fractional = remainder.toString().padStart(decimals, "0");
    const trimmed = fractional.replace(/0+$/g, "");
    const compact = trimmed.length > 6 ? trimmed.slice(0, 6).replace(/0+$/g, "") : trimmed;

    const value = compact.length > 0 ? `${whole.toString()}.${compact}` : whole.toString();
    return `${value}${symbol ? ` ${symbol}` : ""}`;
  } catch {
    return null;
  }
}
