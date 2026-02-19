# Contributing to PAW

Thank you for your interest in contributing to PAW (Personal Agent Wallet)!

## Getting Started

1. Fork the repository
2. Clone your fork locally
3. Install dependencies (see README.md for setup instructions)
4. Create a feature branch from `main`

## Development

- Run `cargo test` for backend tests
- Run `npm --prefix paw-sdk test` for SDK tests
- Run `npm --prefix frontend run build` for the frontend build

## Pull Requests

- Keep PRs focused on a single change
- Include tests for new functionality
- Ensure all existing tests pass
- Update documentation if your change affects the public API

## Code Style

- Rust code follows standard `rustfmt` formatting
- TypeScript/JavaScript follows the project's existing conventions
- Run `cargo fmt` before submitting Rust changes

## License

By contributing, you agree that your contributions will be licensed under the MIT License.
