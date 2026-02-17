import React from "react";
import { IconCheck, IconX } from "../../components/Icons";
import type { ApprovalDecision } from "./shared";

type Size = "sm" | "md";

export function ApprovalDecisionButtons({
  requestId,
  disabled,
  size = "sm",
  onDecision,
}: {
  requestId: string;
  disabled?: boolean;
  size?: Size;
  onDecision: (requestId: string, decision: ApprovalDecision) => Promise<void> | void;
}) {
  const buttonSizeClass = size === "md" ? "" : " btn-sm";

  return (
    <div style={{ display: "flex", gap: "var(--space-2)", flexWrap: "wrap" }}>
      <button
        className={`btn btn-primary${buttonSizeClass}`}
        disabled={disabled}
        onClick={() => onDecision(requestId, "Approve")}
        aria-label={`Approve request ${requestId}`}
      >
        <IconCheck style={{ width: 12, height: 12 }} />
        Approve
      </button>
      <button
        className={`btn btn-danger${buttonSizeClass}`}
        disabled={disabled}
        onClick={() => onDecision(requestId, "Reject")}
        aria-label={`Reject request ${requestId}`}
      >
        <IconX style={{ width: 12, height: 12 }} />
        Reject
      </button>
    </div>
  );
}
