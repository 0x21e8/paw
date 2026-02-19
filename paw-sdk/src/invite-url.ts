export interface ParsedInviteUrl {
  canisterId?: string;
  inviteId: string;
  inviteSecret: string;
}

function readRequiredParam(
  searchParams: URLSearchParams,
  key: "invite_id" | "invite_secret",
): string {
  const value = searchParams.get(key)?.trim();
  if (!value) {
    throw new Error(`Invalid invite URL: missing ${key}`);
  }
  return value;
}

export function parseInviteUrl(inviteUrl: string): ParsedInviteUrl {
  let parsed: URL;
  try {
    parsed = new URL(inviteUrl);
  } catch (error) {
    throw new Error(`Invalid invite URL: ${(error as Error).message}`);
  }

  if (parsed.protocol !== "agentwallet:" || parsed.hostname !== "invite") {
    throw new Error(
      "Invalid invite URL: expected format agentwallet://invite?invite_id=...&invite_secret=...",
    );
  }

  const inviteId = readRequiredParam(parsed.searchParams, "invite_id");
  const inviteSecret = readRequiredParam(parsed.searchParams, "invite_secret");
  const canisterId = parsed.searchParams.get("canister_id")?.trim() || undefined;

  return {
    canisterId,
    inviteId,
    inviteSecret,
  };
}
