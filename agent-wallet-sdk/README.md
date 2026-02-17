# @agent-wallet/sdk

TypeScript SDK for the Agent Wallet ICP canister.

## Features

- Identity bootstrap (`identityPath` load-or-generate with `0o600` file mode)
- Invite claim support for first-run onboarding
- Invite URL parsing (`agentwallet://invite?...`) including canister inference
- Local bootstrap config persistence (`<identityPath>.agent-wallet.json`) for subsequent runs
- Typed canister client with Candid option/variant normalization
- x402 payment orchestration (`fetchWithPayment`)
- EVM intent helpers (`transfer`, `approve`, `contractCall`)
- Raw transaction helpers (`buildSignedEvmTransaction`, `executeRequest`)
- Optional MCP adapter (`createMcpToolServer`)
- Reusable skill bundle in `./skill`

## Prerequisites

- Node.js `20.19.0+`

## Quickstart

```ts
import { AgentWallet } from "@agent-wallet/sdk";

const wallet = await AgentWallet.create({
  canisterId: process.env.AGENT_WALLET_CANISTER_ID,
  host: process.env.ICP_HOST ?? "https://icp-api.io",
  identityPath: process.env.AGENT_WALLET_IDENTITY_PATH ?? "./agent-identity.json",
  inviteUrl: process.env.AGENT_WALLET_INVITE_URL,
  inviteId: process.env.AGENT_WALLET_INVITE_ID,
  inviteSecret: process.env.AGENT_WALLET_INVITE_SECRET,
});

const response = await wallet.fetchWithPayment(
  "https://api.example.com/paid-endpoint",
  undefined,
  { explanation: "Fetch paid resource" },
);

console.log(response.status);

const execution = await wallet.executeRequest(
  "req-123",
  {
    request: ({ method, params }) =>
      provider.request({
        method,
        params,
      }),
  },
  {
    nonce: "7",
    gasLimit: "21000",
    maxFeePerGas: "1000000000",
    maxPriorityFeePerGas: "100000000",
  },
  {
    waitForApproval: true,
  },
);

console.log(execution.broadcastTxHash);
```

## Skill

- `skill/SKILL.md`
- `skill/agent-wallet-cli.mjs`

The same skill is also available at `../skills/agent-wallet/` for direct repository use.
