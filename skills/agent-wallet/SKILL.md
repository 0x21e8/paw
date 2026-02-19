---
name: agent-wallet
description: Use Agent Wallet to pay x402-protected HTTP resources and submit governed EVM transaction intents through an ICP canister. Trigger this skill when an agent needs to fetch a paid endpoint, transfer tokens, call contracts, or inspect wallet identity using AGENT_WALLET_* environment variables.
---

# Agent Wallet Skill

Use `agent-wallet-cli.mjs` for wallet actions.

## Required Environment

- `AGENT_WALLET_IDENTITY_PATH`: path to agent Ed25519 identity JSON file

## Optional Environment

- `AGENT_WALLET_CANISTER_ID`: canister ID (optional when invite URL includes `canister_id` or local bootstrap config exists)
- `ICP_HOST`: defaults to `https://icp-api.io`
- `X402_FACILITATOR_URL`: default x402 facilitator URL override
- `AGENT_WALLET_INVITE_URL`: full invitation URL (`agentwallet://invite?...`) for first-run onboarding
- `AGENT_WALLET_INVITE_ID`: invite ID for first-run claim
- `AGENT_WALLET_INVITE_SECRET`: invite secret for first-run claim

## Commands

`fetch`:

```bash
node {baseDir}/agent-wallet-cli.mjs fetch \
  --url "https://api.example.com/paid-endpoint" \
  --explanation "Fetch market data"
```

`transfer`:

```bash
node {baseDir}/agent-wallet-cli.mjs transfer \
  --chain-id 8453 \
  --token "0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913" \
  --to "0x1111111111111111111111111111111111111111" \
  --amount "1000000" \
  --explanation "Pay vendor invoice #2042"
```

`approve`:

```bash
node {baseDir}/agent-wallet-cli.mjs approve \
  --chain-id 8453 \
  --token "0xToken" \
  --spender "0xSpender" \
  --amount "1000000" \
  --explanation "Approve spend"
```

`call`:

```bash
node {baseDir}/agent-wallet-cli.mjs call \
  --chain-id 8453 \
  --to "0xContract" \
  --calldata "0xabcdef" \
  --explanation "Execute contract call"
```

`sign-tx`:

```bash
node {baseDir}/agent-wallet-cli.mjs sign-tx \
  --request-id "req-123" \
  --nonce "7" \
  --gas-limit "21000" \
  --max-fee-per-gas "1000000000" \
  --max-priority-fee-per-gas "100000000"
```

`send-raw`:

```bash
node {baseDir}/agent-wallet-cli.mjs send-raw \
  --rpc-url "https://mainnet.base.org" \
  --raw-tx-hex "0x02..."
```

`execute`:

```bash
node {baseDir}/agent-wallet-cli.mjs execute \
  --request-id "req-123" \
  --rpc-url "https://mainnet.base.org" \
  --nonce "7" \
  --gas-limit "21000" \
  --max-fee-per-gas "1000000000" \
  --max-priority-fee-per-gas "100000000" \
  --wait-for-approval
```

`create`:

```bash
node {baseDir}/agent-wallet-cli.mjs create \
  --owner-id "abcd...ef" \
  --spec '{ "rules": [...], "conditionSets": [], "aggregations": [] }'
```

`simulate`:

```bash
node {baseDir}/agent-wallet-cli.mjs simulate \
  --policy-ids "policy-123" \
  --method "eth_sendTransaction" \
  --intent '{ "method": "Transfer", "chainId": 8453, "evm": { "kind": "Transfer", "to": "0x1111111111111111111111111111111111111111", "amount": "500000" } }'
```

`info`:

```bash
node {baseDir}/agent-wallet-cli.mjs info
```

## Policy flow notes

Policy flow notes are maintained through `create`, `simulate`, and governance-approved workflows.

## Rules

- Always include a concrete `--explanation` for every payment and EVM action.
- If a response is denied or pending approval, return the policy context to the user and stop.
- Do not mutate parameters to bypass policy decisions.
