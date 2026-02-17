const NETWORK_LABELS: Record<string, string> = {
  "eth-mainnet": "Ethereum",
  "base-mainnet": "Base",
  "arb-mainnet": "Arbitrum",
  "optimism-mainnet": "Optimism",
  "polygon-mainnet": "Polygon",
};

function parseRawTokenAmount(rawBalance: string, decimals: number): number {
  if (!rawBalance) return 0;
  if (rawBalance.startsWith("0x")) {
    return Number(BigInt(rawBalance)) / 10 ** decimals;
  }
  if (/^\d+$/.test(rawBalance)) {
    return Number(BigInt(rawBalance)) / 10 ** decimals;
  }
  const asNumber = Number(rawBalance);
  return Number.isFinite(asNumber) ? asNumber : 0;
}

export function networkLabel(network: string): string {
  if (NETWORK_LABELS[network]) return NETWORK_LABELS[network];
  return network
    .split("-")
    .filter(Boolean)
    .map((part) => part[0].toUpperCase() + part.slice(1))
    .join(" ");
}

export function formatUsd(amount: number): string {
  return new Intl.NumberFormat("en-US", {
    style: "currency",
    currency: "USD",
    maximumFractionDigits: 2,
  }).format(amount);
}

export function extractUsdPortfolioTotal(response: any): {
  totalUsd: number;
  detectedNetwork: string | null;
} {
  const tokens: any[] = response?.data?.tokens ?? [];
  let totalUsd = 0;
  let detectedNetwork: string | null = null;

  for (const token of tokens) {
    if (!detectedNetwork && typeof token?.network === "string") {
      detectedNetwork = token.network;
    }

    const decimals = Number(token?.tokenMetadata?.decimals ?? 18);
    const amount = parseRawTokenAmount(String(token?.tokenBalance ?? "0"), decimals);
    if (!Number.isFinite(amount) || amount <= 0) continue;

    const usdPrice =
      token?.tokenPrices?.find(
        (price: any) =>
          String(price?.currency ?? "").toLowerCase() === "usd"
      )?.value ?? 0;
    const parsedPrice = Number(usdPrice);
    if (!Number.isFinite(parsedPrice) || parsedPrice <= 0) continue;

    totalUsd += amount * parsedPrice;
  }

  return { totalUsd, detectedNetwork };
}
