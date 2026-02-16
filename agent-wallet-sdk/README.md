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
- Optional MCP adapter (`createMcpToolServer`)
- Reusable skill bundle in `./skill`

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
```

## Skill

- `skill/SKILL.md`
- `skill/agent-wallet-cli.mjs`

The same skill is also available at `../skills/agent-wallet/` for direct repository use.
