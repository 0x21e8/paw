# Agent Wallet (ICP, Rust)

`agent-wallet` is an Internet Computer canister that enforces policy-governed request execution for agent-driven EVM actions, including buyer-side x402 payment flows.

## Current MVP Scope

- Deterministic request lifecycle: submit, approve/reject, sign, callbacks, terminalization.
- Multi-tenant user onboarding (`register_user`) with optional controller-issued signup invite codes.
- Self-service wallet creation (`create_wallet`) and wallet-scoped request ownership.
- Buyer-side x402 v2 (`exact`) flow with fail-closed policy checks.
- Canister-owned signing via management canister ECDSA APIs.
- Governed policy mutation with approval workflow and immutable policy versions.
- Stable-memory persistence for users, wallets, requests, audits, replay indexes, and policy history.

## Repository Layout

- `src/lib.rs`: canister entrypoints and orchestration logic.
- `src/domain/*`: domain models and pure validation/transition logic.
- `src/state/*`: stable-memory storage and ID generation.
- `tests/*`: PocketIC integration tests for lifecycle, policy, and multitenant wallet isolation flows.
- `frontend/src/*`: wallet-aware React UI with invite-gated signup and wallet-scoped request views.
- `docs/design/*`: shaping/spec/implementation plans and review tasklists.
- `docs/design/agent-invite-signing-runbook.md`: operator runbook for invite onboarding and transaction-signing request flow.

## Tooling

This project uses `icp-cli` as the default canister toolchain.

### Prerequisites

- Rust toolchain with `wasm32-unknown-unknown` target.
- `icp-cli` installed and available on `PATH`.
- Node.js `20.19.0+` (Vite 7 and SDK tests rely on Node 20 features).

Use `nvm use` in the repository root to select the pinned Node.js version from `.nvmrc`.

## Common Commands

```bash
# Build Rust artifacts
cargo build

# Run unit + integration tests
cargo test --all-targets --all-features

# Run formatting and lint checks
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings

# Start local ICP network
icp network start --background

# Deploy frontend + backend (handles backend init/upgrade args)
./scripts/deploy.sh

# Stop local network
icp network stop
```

## Local Deploy and Init Args

The backend canister has `init(args: InitArgs)`.

`icp deploy` (all canisters) does not expose per-canister args on the command line in `icp-cli` `0.1`, so use:

```bash
./scripts/deploy.sh
```

The script behavior is:
- creates canisters if missing
- deploys frontend
- installs backend with `InitArgs` on first install
- upgrades backend with profile-specific `post_upgrade` args
- applies explicit deploy profiles:
  - `local`: management canister signing, key `dfx_test_key`, signup-gate disabled
  - `playground`: chain-key testing canister signing (`vrqyr-saaaa-aaaan-qzn4q-cai`), key `insecure_test_key_1`, signup-gate disabled
  - `production`: management canister signing, key `key_1`, signup-gate enabled

Recommended reproducible setup is to store backend init args in a checked-in Candid file:

```candid
(
  record {
    config = opt record {
      require_signup_invite_code = opt false;
      ecdsa_key_name = opt "dfx_test_key";
      signing_backend = opt variant { ManagementCanister };
    };
  }
)
```

Then deploy with:

```bash
./scripts/deploy.sh --init-args-file ./deploy/backend-init.args.did.example
```

Deploy directly to public playground-like environments with:

```bash
./scripts/deploy.sh --environment playground
```

Note: `--environment playground` uses `dfx --playground` under the hood for borrowed canisters
(no pre-minted cycles required for create). Non-playground environments continue to use `icp-cli`.
The script writes a temporary `dfx.json` in the project root during this path and restores/removes it on exit.
For playground frontend builds, it injects `VITE_BACKEND_CANISTER_ID` from the reserved backend canister.

Deploy with explicit production profile:

```bash
./scripts/deploy.sh --environment ic --profile production
```

## Candid Generation

The Candid interface is exported from Rust (`ic_cdk::export_candid!()`) and extracted from the compiled Wasm.

Use:

```bash
./scripts/generate-candid.sh backend agent-wallet.did
```

Do not hand-edit `agent-wallet.did`.
