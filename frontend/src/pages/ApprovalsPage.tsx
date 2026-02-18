import React, { useCallback, useEffect, useState } from "react";
import { Link } from "react-router-dom";
import { IconCheck, IconList } from "../components/Icons";
import { useWallet } from "../lib/AuthContext";
import { formatNs, statusBadge, statusLabel, truncate } from "../lib/format";
import { ApprovalDecisionButtons } from "./approvals/ApprovalDecisionButtons";
import {
  DEFAULT_PAGE,
  fallbackApprovalDecision,
  principalToText,
  toBigInt,
  type ApprovalDecision,
  type ApprovalHistoryItem,
  type GetRequestResponse,
  type ListPendingApprovalsResponse,
  type ListWalletRequestsResponse,
  type PendingApprovalItem,
  variantKey,
} from "./approvals/shared";

export function ApprovalsPage() {
  const { call, wallets } = useWallet();

  const [pendingApprovals, setPendingApprovals] = useState<PendingApprovalItem[]>([]);
  const [approvalHistory, setApprovalHistory] = useState<ApprovalHistoryItem[]>([]);

  const [loadingPending, setLoadingPending] = useState(true);
  const [loadingHistory, setLoadingHistory] = useState(true);
  const [pendingError, setPendingError] = useState<string | null>(null);
  const [historyError, setHistoryError] = useState<string | null>(null);
  const [actionInFlight, setActionInFlight] = useState<string | null>(null);

  const loadPendingApprovals = useCallback(async () => {
    setLoadingPending(true);
    setPendingError(null);
    try {
      const response = await call<ListPendingApprovalsResponse>(
        "list_pending_approvals",
        DEFAULT_PAGE,
      );
      setPendingApprovals(response.items ?? []);
    } catch (error) {
      console.warn("Could not load pending approvals:", error);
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
          call<ListWalletRequestsResponse>(
            "list_wallet_requests",
            wallet.wallet_id,
            DEFAULT_PAGE,
          ),
        ),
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
            const detail = await call<GetRequestResponse>("get_request", candidate.id, []);
            const approvalEvent = (detail.audit_events ?? []).find(
              (event) =>
                event.reason_code === "approval_approved" ||
                event.reason_code === "approval_rejected",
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
            console.warn(
              `Could not load audit trail for request ${candidate.id}:`,
              detailError,
            );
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
        }),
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
    } catch (error) {
      console.warn("Could not load approval history:", error);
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

  const handleDecision = useCallback(
    async (requestId: string, decision: ApprovalDecision) => {
      setActionInFlight(requestId);
      try {
        await call("submit_request_approval", requestId, { [decision]: null });
        await Promise.all([loadPendingApprovals(), loadApprovalHistory()]);
      } catch (error) {
        console.warn("Failed to submit decision:", error);
      } finally {
        setActionInFlight(null);
      }
    },
    [call, loadApprovalHistory, loadPendingApprovals],
  );

  return (
    <div>
      <div className="page-header animate-in">
        <h1>Approvals</h1>
        <p>
          Review pending approvals and decision history. Click any request ID to open
          detailed context.
        </p>
      </div>

      <div className="card animate-in stagger-1" style={{ marginBottom: "var(--space-6)" }}>
        <div className="card-header">
          <h2>Pending Approvals</h2>
          <button className="btn btn-ghost btn-sm" onClick={() => void loadPendingApprovals()} disabled={loadingPending}>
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
            {[1, 2, 3].map((item) => (
              <div key={item} className="skeleton" style={{ height: 56, marginBottom: 8 }} />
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
                  <tr key={item.request_id}>
                    <td>
                      <Link
                        className="address"
                        to={`/approvals/${encodeURIComponent(item.request_id)}`}
                        aria-label={`Open details for request ${item.request_id}`}
                      >
                        {truncate(item.request_id, 8, 6)}
                      </Link>
                    </td>
                    <td>
                      <code className="mono" style={{ fontSize: "var(--text-xs)", color: "var(--text-secondary)" }}>
                        {truncate(principalToText(item.agent_principal), 8, 5)}
                      </code>
                    </td>
                    <td style={{ color: "var(--text-tertiary)" }}>{formatNs(item.created_at_ns)}</td>
                    <td style={{ textAlign: "right" }}>
                      <div style={{ display: "flex", justifyContent: "flex-end" }}>
                        <ApprovalDecisionButtons
                          requestId={item.request_id}
                          disabled={actionInFlight === item.request_id}
                          onDecision={handleDecision}
                        />
                      </div>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>

      <div className="card animate-in stagger-2">
        <div className="card-header">
          <h2>Approval History</h2>
          <button className="btn btn-ghost btn-sm" onClick={() => void loadApprovalHistory()} disabled={loadingHistory}>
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
            {[1, 2, 3].map((item) => (
              <div key={item} className="skeleton" style={{ height: 44, marginBottom: 8 }} />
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
                  <tr key={item.id}>
                    <td>
                      <Link
                        className="address"
                        to={`/approvals/${encodeURIComponent(item.id)}`}
                        aria-label={`Open details for request ${item.id}`}
                      >
                        {truncate(item.id, 8, 6)}
                      </Link>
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
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>
    </div>
  );
}
