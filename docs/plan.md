# Spantry plan

How Spantry gets built, in Rust, from an empty repository. The goals are in [vision.md](vision.md). This document is the work queue: finished steps are deleted, not ticked off.

## Design decisions

### One domain, thin surfaces

All logic lives in one domain crate. Every surface (the CLI, the HTTP API that Athenus and Home Assistant call, and later an MCP server for agents) is a thin layer that parses input, calls one domain entry point and renders the result. A capability is finished when both the CLI and the HTTP API can drive it.

### Most consumption is known from the plan

Speech egress depends on a home speech system that does not exist yet, and an inventory that only stays correct if every removal is spoken aloud will drift. So the plan drives the inventory instead:

- Cooking a planned batch deducts the recipe's ingredients and adds the result as an inventory item of its own: N portions of a dish, in the freezer or fridge, with their own expiry.
- Eating a planned matlåda deducts one portion.
- Speech (and the CLI until speech exists) handles what the plan cannot know: snacks, spoilage, an unplanned meal, a correction.

This makes Spantry useful before any egress hardware exists, and makes speech a correction channel instead of the only source of truth.

### Expiry model

An item's expiry is derived, not typed in:

- Unopened: the printed best-before date when known, otherwise a default shelf life for the product category and storage location.
- Opened: the earlier of the printed date and the opening date plus the category's opened shelf life for that location.
- Moving an item (fridge to freezer) recomputes it.

The shelf-life table is data (category by location by opened state), seeded from Livsmedelsverket guidance, and editable without code changes.

### Quantities and units

The hardest part of the domain. A receipt says "Mjölk 1,5 l", a recipe says "2 dl mjölk" and "3 ägg", a pack of minced meat says "500 g". The domain needs a quantity type with a dimension (mass, volume, count) and per-product conversions where dimensions meet (one egg is about 60 g, one can is 400 g). Getting this right early decides whether the shopping list can be trusted. It is built in step 1 and kept strict: a quantity that cannot be converted is an error to surface, never a guess.

### Storage and hosting

Single user, single home: SQLite in one file, accessed through a repository trait so tests use the real schema on a temporary database. One server process owns the database; the CLI calls the domain directly through the same composition root.

### External systems behind traits

Each external system gets a trait in the domain, named for its intent, with the implementation in its own crate:

| Trait | First implementation | Later |
|---|---|---|
| `Store` (inventory, recipes, plans) | SQLite | |
| `ReceiptReader` (photo to purchased lines) | Vision model from a large provider | |
| `PurchaseSource` (pull recent purchases) | ICA, unofficial | Other chains if they open up |
| `Calendar` (meal demand in, cooking sessions out) | Athenus | |
| `Clock` | System clock | Fixed clock in tests |

### Crate layout

```
crates/
  spantry-domain/   types, rules, planning; traits for every external system
  spantry-sqlite/   Store implementation and migrations
  spantry-cli/      clap binary; composition root for local use
  spantry-server/   axum HTTP API; composition root for the running service
```

Further adapter crates (vision model, ICA, Athenus, MCP) are added when their step starts, not before.

### Tooling

- Rust stable, edition 2024, pinned in `mise.toml`.
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` in CI on every PR.
- Libraries: `serde`, `thiserror` for the error hierarchy, `tracing` for logs, `clap` for the CLI, `axum` and `tokio` for the server, `sqlx` with SQLite for storage (checked queries, built-in migrations), `chrono` for dates (the most established choice).

## Steps

Each step is a usable vertical slice, verified and merged before the next starts.

### 0. Scaffold

Cargo workspace with the four crates, `mise.toml`, `.gitignore`, `.gitattributes` (LF), CI workflow, `CLAUDE.md` with the commands, and a README. Nothing behavioural.

### 1. Inventory with expiry

Products, categories, storage locations, quantities with units, opened state. Add, list (sorted by expiry), open, move, consume a quantity, discard. Shelf-life table seeded for the common categories. CLI only.

### 2. Recipes and the batch rotation

Recipes with ingredient quantities and yield in portions. Recipe tags for the three kinds of cooking: batch dish, solo meal, dinner party course. The rotation: the set of batch dishes in use and how recently each was cooked.

### 3. Meal plan and cooking sessions

Demand entered by hand for now (for example "5 lunches and 3 dinners next week"). Spantry proposes which batch dishes to cook and when, preferring ingredients that expire soon and keeping the rotation varied. Recording a cooking session deducts ingredients and adds dish portions. Eating a portion deducts it.

### 4. Shopping list

What the plan needs minus what the inventory will still hold at the time, counting expiry. Grouped for the shop. This is the first point where Spantry answers "what do I need to buy".

### 5. HTTP API and deployment

The same capabilities over HTTP, run as a service in the home. This is the surface the integrations in the following steps build on.

### 6. Ingress from purchases

Receipt photos through a vision model (works for every store, including paper ICA receipts), mapping receipt lines to products with a review step for lines it cannot match. Then the ICA purchase history as a second source behind `PurchaseSource`, accepted as fragile: when it breaks, photos still work.

### 7. Athenus integration

Read meal demand from the calendar (workdays, evenings away, guests) instead of entering it by hand, and write cooking sessions back as events. Dinner parties: a menu in Spantry linked to the Athenus event, so opening the event shows the plan. Needs the Athenus API contract agreed first, in both repositories.

### 8. Speech and sensors

Spantry exposes "took X out" and "ate a portion of Y" as plain domain commands. The home speech system is a client of the HTTP API; door sensors via Home Assistant mark the start of a removal. Spantry does not do speech recognition itself.

### 9. Agents

An MCP server over the same domain entry points, so an agent can read the inventory and plan and propose orders. Automatic ordering needs a grocery ordering API; none is known to exist for ICA today, so this step starts with finding one.

## Open questions

- Athenus: what its API looks like and how it represents meals and guests. Settled at the start of step 7, together with the Athenus side.
- Hosting: which machine in the home runs the server. Settled at the start of step 5.
