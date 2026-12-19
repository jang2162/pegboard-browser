# Contributing

Issues and pull requests are welcome. The developer documents are in Korean.

## Build and test

You need macOS on Apple silicon. `rust-toolchain.toml` pins the Rust version, and rustup installs it.

```bash
cargo build --release
scripts/fetch-agent-browser.sh
```

Run these before you open a pull request:

```bash
cargo fmt --all --check
cargo clippy --workspace --tests -- -D warnings
cargo test --workspace
```

`cargo test --workspace` starts no browser. Tests marked `#[ignore]` open real browser windows. [Development and testing](docs/guides/development.md) explains how to run them and how to build the Chromium fork.

## Rules

- Do not weaken the isolation between an agent, other sessions and the person's profiles. Keep the suites `e2e_isolation` and `e2e_mcp_isolation`.
- Never write secrets to logs, errors or recordings.
- Put new browser code in `browser/pegboard/`, not in Chromium's own files. Keep the patches in `browser/patches/` small.
- Use placeholders such as `pegboard.example.invalid` for server names. Do not commit real host names, keys or home directory paths.
- Update `THIRD_PARTY.md` when you add or upgrade a dependency.
- When you change an English user document, change its Korean translation in the same pull request.

Write commit messages in English as `<type>(<scope>): <summary>`, for example `fix(core): close a popup the guard refused`.
