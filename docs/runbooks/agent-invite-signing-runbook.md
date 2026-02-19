# Agent Invite + Signing Runbook (agent-first CLI)

This runbook documents the working flow to onboard an agent via invite and submit a governed transaction request using the agent-first CLI.

## What Was Fixed

- Backend wallet lookup for invited agents:
  - `list_my_wallets_internal` now returns the linked wallet for an active agent principal (not only owner principals).
  - File: `src/lib.rs`.
- Backend submit authorization for invited agents:
  - `submit_agent_wallet_request_internal` and `submit_x402_payment_request_internal` now authorize active linked agents via `ensure_active_wallet_submitter`.
  - Files: `src/lib.rs`, `src/service/guards.rs`.
- SDK identity persistence compatibility:
  - Identity storage now supports JSON identity persistence (`toJSON`/`fromJSON`) with PEM fallback.
  - Default identity path is now `./agent-identity.json`.
  - Files: `agent-wallet-sdk/src/identity.ts`, `agent-wallet-sdk/src/index.ts`, skill CLI files.

## Validated Tests

- New/updated regression tests:
  - `tests::list_my_wallets_includes_wallet_linked_to_agent_principal`
  - `tests::submit_request_allows_linked_agent_wallet_access`
  - `service::guards::tests::ensure_active_wallet_submitter_allows_linked_active_agent`
  - `service::guards::tests::ensure_active_wallet_submitter_rejects_inactive_agent`
- Full `cargo test` passes after changes.

## Mainnet Invite Flow (agent-first)

1. Set environment.

```bash
export AGENT_WALLET_INVITE_URL='agentwallet://invite?canister_id=<CANISTER_ID>&invite_id=<INVITE_ID>&invite_secret=<INVITE_SECRET>'
export AGENT_WALLET_IDENTITY_PATH='./agent-identity.json'
```

2. Claim invite and resolve wallet.

```bash
agent-wallet auth claim --invite "$AGENT_WALLET_INVITE_URL"
agent-wallet auth status
agent-wallet wallet show
```

Expected output includes canonical success envelope values:
- `principal`
- `walletId`
- `evmAddress`
- `chainId`

## Submit Transaction Request (Primary Path)

Use the `send` command (primary v1 transfer path) with deterministic `dedupKey` and optional `--wait-for-approval` for synchronous completion.

```bash
DEDUPE_KEY="agent-signing-$(date +%s)"
REQUEST_PAYLOAD='{"to":"0x1111111111111111111111111111111111111111","chainId":"8453","amount":"1"}'

agent-wallet send \
  --dedup-key "$DEDUPE_KEY" \
  --to "0x1111111111111111111111111111111111111111" \
  --chain-id 8453 \
  --amount 1 \
  --token "0x0000000000000000000000000000000000000000" \
  --wait-for-approval
```

3. Recover request state and continue if needed.

```bash
agent-wallet request get --request-id <requestId>
agent-wallet request resume --request-id <requestId> --trace-id "$DEDUPE_KEY"
```

### Input and Safety Rules

- Addresses must be lowercase hex with `0x` prefix.
- Uppercase hex in `to` or `token` is rejected with `preflight_invalid_to`.
- `send` and `x402 pay` are fail-closed when required dedup/trace constraints are missing.
- For default policy behavior, expect:
  - `status = PendingApproval`
  - `policy_decision = Escalate`
  - `reason_code = policy_default_owner_approval`

### X402 Payment (Optional Alternate Payment Flow)

Use `x402 pay <url> --dedup-key ...` for paid resource flows that include buyer-side payment.

```bash
agent-wallet x402 pay https://example.com/paid-endpoint \
  --dedup-key "$DEDUPE_KEY"
```

## Common Errors and Meaning

- `wallet_not_found` / empty `list_my_wallets` for agent principal:
  - Backend does not include agent-linked wallet lookup (fixed in this branch).
- `unauthorized_wallet_owner` for invited agent submit:
  - Backend submit guard is owner-only (fixed in this branch).
- `preflight_unsupported_method`:
  - Intent method is not `eth_sendTransaction`.
- `preflight_invalid_to`:
  - Invalid or non-lowercase address format.
