import type { AgentWallet } from "../index.js";

export function createMcpToolServer(wallet: AgentWallet) {
  return {
    tools: {
      fetch_with_payment: async (input: {
        url: string;
        method?: string;
        headers?: Record<string, string>;
        body?: string;
        explanation?: string;
        dedup_key?: string;
      }) => {
        const response = await wallet.fetchWithPayment(
          input.url,
          {
            method: input.method,
            headers: input.headers,
            body: input.body,
          },
          {
            explanation: input.explanation,
            dedupKey: input.dedup_key,
          },
        );

        return {
          status: response.status,
          headers: Object.fromEntries(response.headers.entries()),
          body: await response.text(),
        };
      },
      transfer_token: async (input: {
        chain_id: number;
        token?: string;
        to: string;
        amount: string;
        explanation: string;
        dedup_key?: string;
      }) => {
        return wallet.transfer({
          chainId: input.chain_id,
          token: input.token,
          to: input.to,
          amount: input.amount,
          explanation: input.explanation,
          dedupKey: input.dedup_key,
        });
      },
      get_wallet_info: async () => {
        return wallet.getWalletInfo();
      },
    },
  };
}
