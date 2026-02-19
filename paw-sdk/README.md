# @paw/sdk

TypeScript SDK for the PAW ICP canister.

## Features

- Identity bootstrap (`identityPath` load-or-generate with `0o600` file mode)
- Invite claim support for first-run onboarding
- Invite URL parsing (`agentwallet://invite?...`) including canister inference
- Local bootstrap config persistence (`<identityPath>.paw.json`) for subsequent runs
- Typed canister client with Candid option/variant normalization
- Agent-first x402 orchestration (`fetchWithPayment`)
- Agent-first send flow (`submit_request`) and native/token intent helpers
- Raw transaction helpers (`buildSignedEvmTransaction`, `executeRequest`)
- Optional MCP adapter (`createMcpToolServer`)
- Reusable skill bundle in `./skill`

## Prerequisites

- Node.js `20.19.0+`

## Quickstart

```ts
import { AgentWallet } from "@paw/sdk";

const wallet = await AgentWallet.create({
  canisterId: process.env.PAW_CANISTER_ID,
  host: process.env.ICP_HOST ?? "https://icp-api.io",
  identityPath: process.env.PAW_IDENTITY_PATH ?? "./agent-identity.json",
  inviteUrl: process.env.PAW_INVITE_URL,
  inviteId: process.env.PAW_INVITE_ID,
  inviteSecret: process.env.PAW_INVITE_SECRET,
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

## CLI (agent-first)

The SDK publishes one canonical agent-first CLI: `paw`.

- `auth claim --invite ...` and `auth status`
- `wallet show` and `wallet balance --chain-id ...`
- `send --to ... --amount ... --chain-id ... --dedup-key ...`
- `x402 pay <url> --dedup-key ...`
- `request get|wait|resume`, `policy create|simulate|change-submit|change-decide`
- `diag explain` and `diag reason`

Out-of-scope for agent-facing CLI commands:
- `approve`, `call`, `transfer`, `execute`, `draft`, `activate`, `bind`

Run the binary via the package install path or via the thin wrapper scripts under `skills/paw`.

## Invocation policy

- Production/autonomous runners must use a pinned installed binary.
  - `npm install -g @paw/sdk@<exact-version>`
  - `paw ...`
- `npx` is dev/bootstrap-only and must be pinned to an exact version.
  - `npx @paw/sdk@<exact-version> paw ...`
  - `npx -y @paw/sdk@<exact-version> ...` is preferred for non-interactive CI.
- Avoid floating installs in automation (for example, plain `npx @paw/sdk` without `@<version>`).

## Skill

- `skill/SKILL.md`
- `skill/paw-cli.mjs`

The same skill is also available at `../skills/paw/` for direct repository use.
