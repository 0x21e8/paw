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

## Tooling

This project uses `icp-cli` as the default canister toolchain.

### Prerequisites

- Rust toolchain with `wasm32-unknown-unknown` target.
- `icp-cli` installed and available on `PATH`.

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
./scripts/deploy.sh --approver "<non-anonymous-principal>"

# Stop local network
icp network stop
```

## Local Deploy and Init Args

The backend canister has `init(args: InitArgs)` and requires non-anonymous approvers on first install.

`icp deploy` (all canisters) does not expose per-canister args on the command line in `icp-cli` `0.1`, so use:

```bash
./scripts/deploy.sh --approver "<non-anonymous-principal>"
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
    approvers = vec {
      principal "rrkah-fqaaa-aaaaa-aaaaq-cai";
    };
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
./scripts/deploy.sh --environment playground --approver "<non-anonymous-principal>"
```

Deploy with explicit production profile:

```bash
./scripts/deploy.sh --environment ic --profile production --approver "<non-anonymous-principal>"
```

If your default identity is still anonymous (`2vxsx-fae`), create and select a named identity first:

```bash
icp identity new local-dev
icp identity default local-dev
icp identity principal
```

## Candid Generation

The Candid interface is exported from Rust (`ic_cdk::export_candid!()`) and extracted from the compiled Wasm.

Use:

```bash
./scripts/generate-candid.sh backend agent-wallet.did
```

Do not hand-edit `agent-wallet.did`.
