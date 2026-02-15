/** Truncate an address / principal for display: abcde...xyz */
export function truncate(str: string, start = 6, end = 4): string {
  if (str.length <= start + end + 3) return str;
  return `${str.slice(0, start)}...${str.slice(-end)}`;
}

/** Format nanosecond timestamp to locale string */
export function formatNs(ns: bigint | number): string {
  const ms = Number(BigInt(ns) / 1_000_000n);
  return new Date(ms).toLocaleString("en-US", {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
  });
}

/** Format nanosecond timestamp to relative time */
export function timeAgo(ns: bigint | number): string {
  const ms = Number(BigInt(ns) / 1_000_000n);
  const diff = Date.now() - ms;
  const seconds = Math.floor(diff / 1000);
  if (seconds < 60) return "just now";
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes}m ago`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours}h ago`;
  const days = Math.floor(hours / 24);
  return `${days}d ago`;
}

/** Format token amount from base units */
export function formatTokenAmount(
  baseUnits: string | bigint | number,
  decimals = 18,
  maxFrac = 4
): string {
  const raw = BigInt(baseUnits);
  const divisor = 10n ** BigInt(decimals);
  const whole = raw / divisor;
  const frac = raw % divisor;
  const fracStr = frac.toString().padStart(decimals, "0").slice(0, maxFrac);
  const trimmed = fracStr.replace(/0+$/, "");
  return trimmed ? `${whole}.${trimmed}` : whole.toString();
}

/** Copy text to clipboard, return true on success */
export async function copyToClipboard(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

/** Map RequestStatus variant to a user-friendly label */
export function statusLabel(status: Record<string, null> | string): string {
  const key = typeof status === "string" ? status : Object.keys(status)[0];
  const map: Record<string, string> = {
    Created: "Created",
    PendingApproval: "Pending Approval",
    Approved: "Approved",
    Processing: "Processing",
    Confirmed: "Confirmed",
    Failed: "Failed",
    Rejected: "Rejected",
    Cancelled: "Cancelled",
    SignedPaymentPayload: "Signed",
    SubmittedWithPaymentHeader: "Submitted",
    PaidAndDelivered: "Paid",
    PaymentFailed: "Payment Failed",
  };
  return map[key] ?? key;
}

/** Map status to badge variant */
export function statusBadge(
  status: Record<string, null> | string
): string {
  const key = typeof status === "string" ? status : Object.keys(status)[0];
  const map: Record<string, string> = {
    Created: "neutral",
    PendingApproval: "warning",
    Approved: "info",
    Processing: "info",
    Confirmed: "accent",
    Failed: "danger",
    Rejected: "danger",
    Cancelled: "neutral",
    PaidAndDelivered: "accent",
    PaymentFailed: "danger",
  };
  return map[key] ?? "neutral";
}
