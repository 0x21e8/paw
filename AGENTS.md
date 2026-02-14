# Project Agent Instructions

## Delivery workflow
- Use `icp-cli` as the default toolchain to set up and drive this project (network, build, deploy, and related lifecycle tasks).
- Follow TDD: write or update tests first, implement incrementally, and keep tests green throughout development.
- Maintain extensive automated test coverage with both unit tests and integration tests for each implemented feature.
- Use PocketIC for Internet Computer integration test execution.

## Documentation workflow
- Treat `docs/design/` as a primary source of truth for requirements, architecture/design decisions, and user flows.
- Keep `docs/learnings.md` updated with important learnings, root-cause notes, and practical problem-solution writeups discovered during implementation.

## Validation and commits
- After each feature is implemented, create a git commit.
- Before committing, run pre-commit hooks and ensure strict validation passes:
  - all tests pass
  - linter passes
  - clippy passes
