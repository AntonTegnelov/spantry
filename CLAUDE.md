# Spantry

Stage: alpha

Food inventory and meal planning, in Rust. Read [docs/vision.md](docs/vision.md) for the goals and [docs/plan.md](docs/plan.md) for the design decisions and the build order before changing behaviour.

## Layout

- `crates/spantry-domain`: all logic, and a trait for every external system. No I/O.
- `crates/spantry-sqlite`: the SQLite store.
- `crates/spantry-http`: the JSON API over HTTP and the MCP endpoint for agents, thin surfaces like the CLI.
- `crates/spantry-cli`: the `spantry` binary, a thin surface and composition root; `spantry serve` runs the API.
- `infra`: the systemd units, the installer and the guide for running it as a service.

SQL migrations live in `crates/spantry-sqlite/migrations` and run in the order of `MIGRATIONS` in its `src/lib.rs`. Add a new numbered file there; never edit one that has been applied.

## Commands

The toolchain is pinned in `mise.toml`; run everything through it.

```
mise exec -- cargo fmt --all
mise exec -- cargo clippy --workspace --all-targets --locked -- -D warnings
mise exec -- cargo test --workspace --locked
```

CI runs the same format check, clippy and tests on every pull request. All three must be clean before a PR is marked ready. To try the CLI against a throwaway database: `mise exec -- cargo run -q -p spantry-cli -- --db /tmp/try.db list`.
