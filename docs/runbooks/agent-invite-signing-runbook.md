# Agent Invite + Signing Runbook

This runbook documents the working flow to onboard an agent via invite and submit a transaction request for signing/approval.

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

## Mainnet Invite Flow

1. Set environment.

```bash
export AGENT_WALLET_INVITE_URL='agentwallet://invite?canister_id=<CANISTER_ID>&invite_id=<INVITE_ID>&invite_secret=<INVITE_SECRET>'
export AGENT_WALLET_IDENTITY_PATH='./agent-identity.json'
```

2. Claim invite and resolve wallet.

```bash
node skills/agent-wallet/agent-wallet-cli.mjs info
```

Expected output includes:
- `principal`
- `walletId`
- `evmAddress`

## Submit Transaction Request (Current Reliable Path)

At the time of this runbook, the CLI `transfer` helper may fail on this backend because it submits method `evm_transfer`, while preflight expects `eth_sendTransaction`.

Use direct actor submission with canonical intent shape:

```bash
node --input-type=module <<'EOF'
import fs from 'node:fs/promises';
import { HttpAgent, Actor } from '@icp-sdk/core/agent';
import { Ed25519KeyIdentity } from '@icp-sdk/core/identity';
import { idlFactory } from './agent-wallet-sdk/dist/src/generated/declarations/agent-wallet.did.js';

const canisterId = 'u72sn-7aaaa-aaaab-qadkq-cai';
const host = 'https://icp-api.io';
const walletId = 'wlt-00000000000000000001';
const dedup = `agent-signing-${Date.now()}`;

const identity = Ed25519KeyIdentity.fromJSON(await fs.readFile('./agent-identity.json', 'utf8'));
const agent = HttpAgent.createSync({ host, identity });
const actor = Actor.createActor(idlFactory, { agent, canisterId });

const result = await actor.submit_agent_wallet_request({
  wallet_id: walletId,
  explanation: 'Agent signing request',
  dedup_key: [dedup],
  intent: {
    method: 'eth_sendTransaction',
    chain_id: 8453n,
    evm: {
      Transfer: {
        to: '0x1111111111111111111111111111111111111111',
        token: ['0x833589fcd6edb6e08f4c7c32d4f71b54bda02913'],
        amount: '1',
      },
    },
  },
});

console.log(JSON.stringify(result, (_k, v) => (typeof v === 'bigint' ? v.toString() : v), 2));
EOF
```

### Important Input Rules

- Addresses must be lowercase hex with `0x` prefix.
- Uppercase hex in `to` or `token` is rejected with `preflight_invalid_to`.
- For default policy behavior, expect:
  - `status = PendingApproval`
  - `policy_decision = Escalate`
  - `reason_code = policy_default_owner_approval`

## Common Errors and Meaning

- `wallet_not_found` / empty `list_my_wallets` for agent principal:
  - Backend does not include agent-linked wallet lookup (fixed in this branch).
- `unauthorized_wallet_owner` for invited agent submit:
  - Backend submit guard is owner-only (fixed in this branch).
- `preflight_unsupported_method`:
  - Intent method is not `eth_sendTransaction`.
- `preflight_invalid_to`:
  - Invalid or non-lowercase address format.
