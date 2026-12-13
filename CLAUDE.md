# Spantry

Food inventory and meal planning, in Rust. Read [docs/vision.md](docs/vision.md) for the goals and [docs/plan.md](docs/plan.md) for the design decisions and the build order before changing behaviour.

## Layout

- `crates/spantry-domain`: all logic, and a trait for every external system. No I/O.
- `crates/spantry-sqlite`: the SQLite store.
- `crates/spantry-cli`: the `spantry` binary, a thin surface and composition root.

## Commands

The toolchain is pinned in `mise.toml`; run everything through it.

```
mise exec -- cargo fmt --all
mise exec -- cargo clippy --workspace --all-targets --locked -- -D warnings
mise exec -- cargo test --workspace --locked
```

All three must be clean before a PR is marked ready.
