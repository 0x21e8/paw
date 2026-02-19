---
name: agent-wallet
description: Use Agent Wallet to run machine-first ICP x402 payment and governed EVM flows through the canonical CLI.
---

# Agent Wallet Skill

Use the canonical `agent-wallet` command (or local shim entrypoints) for wallet actions.

## Required Environment

- `AGENT_WALLET_IDENTITY_PATH`: path to agent Ed25519 identity JSON file

## Optional Environment

- `AGENT_WALLET_CANISTER_ID`: canister ID (optional when invite URL includes `canister_id` or local bootstrap config exists)
- `ICP_HOST`: defaults to `https://icp-api.io`
- `AGENT_WALLET_PROFILE`: profile (`ic`, `local`, etc.), defaults to `ic`
- `X402_FACILITATOR_URL`: default x402 facilitator URL override
- `AGENT_WALLET_INVITE_URL`: full invitation URL (`agentwallet://invite?...`) for first-run onboarding
- `AGENT_WALLET_INVITE_ID`: invite ID for first-run claim
- `AGENT_WALLET_INVITE_SECRET`: invite secret for first-run claim

## Commands

`auth claim`:

```bash
agent-wallet auth claim --invite "agentwallet://invite?invite_id=...&invite_secret=...&canister_id=..."
```

`auth status`:

```bash
agent-wallet auth status
```

`wallet show`:

```bash
agent-wallet wallet show --chain-id 8453 --wallet-id wallet-1
```

`wallet balance`:

```bash
agent-wallet wallet balance --chain-id 8453 --token "0xA0b86991C6218b36c1D19D4a2e9Eb0cE3606eb48"
```

`x402 pay`:

```bash
agent-wallet x402 pay "https://api.example.com/paid-endpoint" --dedup-key "run-1" --max-amount "1000000000000000000"
```

`send`:

```bash
agent-wallet send --chain-id 8453 --to "0x1111111111111111111111111111111111111111" --amount "1000000" --explanation "Pay treasury invoice"
```

`policy create` (operator/governance profile required):

```bash
agent-wallet policy create --owner-id "abcd...ef" --spec '{ "rules": [], "condition_sets": [], "aggregations": [] }'
```

`policy simulate`:

```bash
agent-wallet policy simulate --policy-ids "policy-123" --method "eth_sendTransaction" --intent '{ "chainId": 8453, "kind": "Transfer", "to": "0x111111...", "amount": "1000" }'
```

`policy change-submit` / `policy change-decide` (operator/governance profile required):

```bash
agent-wallet policy change-submit --policy-id "policy-1" --base-version 3 --proposed-spec '{ "rules": [], "condition_sets": [], "aggregations": [] }' --explanation "Raise spend cap"
agent-wallet policy change-decide --change-id "chg-1" --decision approve
```

`tx submit-network`:

```bash
agent-wallet tx submit-network --request-id "req-123" --rpc-url "https://mainnet.base.org" --nonce "7" --gas-limit "21000" --max-fee-per-gas "1000000000" --max-priority-fee-per-gas "100000000"
```

`request list` / `request get` / `request wait` / `request resume`:

```bash
agent-wallet request list
agent-wallet request get --request-id "req-123"
agent-wallet request wait --request-id "req-123" --timeout-ms 120000
agent-wallet request resume --dedup-key "run-1"
```

`diag explain`:

```bash
agent-wallet diag explain --request-id "req-123"
agent-wallet diag reason --reason-code policy_default_deny
```

`info`:

```bash
agent-wallet info
```

## Notes

- `approval` is not a direct CLI namespace in this flow. Observe pending approvals via `request` command output.
- `transfer`, `approve`, `call`, `execute`, `policy activate`, and `policy bind` are not exposed on the agent CLI.

## Rules

- Always include a concrete `--explanation` for governed wallet actions.
- Preserve command IDs and request IDs in logs and diagnostics.
- Keep execution deterministic and prefer request state transitions over ad hoc retries.
