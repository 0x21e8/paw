# Project Agent Instructions

## Delivery workflow
- Use `icp-cli` as the default toolchain to set up and drive this project (network, build, deploy, and related lifecycle tasks).
- Follow TDD: write or update tests first, implement incrementally, and keep tests green throughout development.
- Do extensive tests. Try to identify edge cases and ICP specifics. Be aware of the ICP security best practices
- DO NOT edit tests to pass tests later on. If this is necessary communicate with the user.
- Maintain extensive automated test coverage with both unit tests and integration tests for each implemented feature.
- Use PocketIC for Internet Computer integration test execution.
- Candid is generated from Rust canister code via `ic_cdk::export_candid!()` and extracted from the compiled Wasm using `./scripts/generate-candid.sh backend agent-wallet.did` (automatically run by `.githooks/pre-commit`); do not hand-edit `agent-wallet.did`.
- We are still in the development phase without users, as such we don't care about backward compatbility and can reinstall the canister and wipe the stable memory.

## Documentation workflow
- Treat `docs/design/` as a primary source of truth for requirements, architecture/design decisions, and user flows.
- Keep `docs/learnings.md` updated with important learnings, root-cause notes, and practical problem-solution writeups discovered during implementation. Keep it short and concise. Try to compact it regularly.

## Validation and commits
- After each feature is implemented, create a git commit.
- Before committing, run pre-commit hooks and ensure strict validation passes:
  - all tests pass
  - linter passes
  - clippy passes
