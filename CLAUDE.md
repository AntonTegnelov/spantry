# Spantry

Stage: alpha

Food inventory and meal planning, in Rust. Read [docs/vision.md](docs/vision.md) for the goals and [docs/plan.md](docs/plan.md) for the design decisions and the build order before changing behaviour.

## Layout

- `crates/spantry-domain`: all logic, and a trait for every external system. No I/O.
- `crates/spantry-sqlite`: the SQLite store.
- `crates/spantry-claude`: reads receipts with Claude; the prompt is `src/instructions.md`.
- `crates/spantry-http`: the JSON API over HTTP and the MCP endpoint for agents, thin surfaces like the CLI.
- `crates/spantry-cli`: the `spantry` binary, a thin surface and composition root; `spantry serve` runs the API.
- `infra`: the systemd units, the installer and the guide for running it as a service.

SQL migrations live in `crates/spantry-sqlite/migrations` and run in the order of `MIGRATIONS` in its `src/lib.rs`. Add a new numbered file there; never edit one that has been applied.

## Commands

The toolchain is pinned in `mise.toml`; run everything through it.

```
mise exec -- cargo fmt --all
mise run lint
mise run test
mise run release
```

Builds and tests have to fit in 2.8 GB of memory, or the container stalls the whole server. So:

- Use the `mise run` tasks for anything that compiles. They take one lock, so only one heavy run goes at a time, and `.cargo/config.toml` limits the jobs. Arguments are passed on: `mise run test -- -p spantry-sqlite`.
- Leave the build output in `target`. `/tmp` and `/dev/shm` are memory.
- A test keeps its database in a folder of its own in `/tmp/spantry-tests`, clears it first and removes it after.

CI runs the same format check, clippy and tests on every pull request. All three must be clean before a PR is marked ready. To try the CLI against a throwaway database: `mise exec -- cargo run -q -p spantry-cli -- --db /tmp/try.db list`.
