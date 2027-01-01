# Spantry plan

How Spantry gets built, in Rust, from an empty repository. The goals are in [vision.md](vision.md). This document is the work queue: finished steps are deleted, not ticked off.

## Design decisions

### One domain, thin surfaces

All logic lives in one domain crate. Every surface (the CLI, the HTTP API that Home Assistant and the speech system call, and the MCP endpoint for agents) is a thin layer that parses input, calls one domain entry point and renders the result. A capability is finished when both the CLI and the HTTP API can drive it.

### Most consumption is known from the plan

Speech egress depends on a home speech system that does not exist yet, and an inventory that only stays correct if every removal is spoken aloud will drift. So the plan drives the inventory instead:

- Cooking a planned batch deducts the recipe's ingredients and adds the result as an inventory item of its own: N portions of a dish, in the freezer or fridge, with their own expiry.
- Eating a planned matlåda deducts one portion.
- Speech (and the CLI until speech exists) handles what the plan cannot know: snacks, spoilage, an unplanned meal, a correction.

This makes Spantry useful before any egress hardware exists, and makes speech a correction channel instead of the only source of truth.

### Expiry model

An item's expiry is derived, not typed in:

- Unopened: the printed best-before date when known, otherwise a default shelf life for the product category and storage location.
- Opened: the opening date plus the category's opened shelf life for that location, but never later than the item would have lasted unopened.
- In the freezer: the freezing date plus the category's freezer shelf life; the printed date no longer applies.
- Moving an item restarts its storage date, so the expiry is recomputed for the new location.

The shelf-life table is data (category by location by opened state), seeded with rough starting values and edited with `spantry shelf-life set`. Its categories are the only valid ones, which catches typos. Expiry is derived on every read, so a changed shelf life applies to items already stored.

### Quantities and units

The hardest part of the domain. A receipt says "Mjölk 1,5 l", a recipe says "2 dl mjölk" and "3 ägg", a pack of minced meat says "500 g". The domain needs a quantity type with a dimension (mass, volume, count) and per-product conversions where dimensions meet (one egg is about 60 g, one can is 400 g). Getting this right early decides whether the shopping list can be trusted. Quantities count thousandths of a gram, millilitre or piece, so half a teaspoon or half an onion is exact, and they parse Swedish kitchen units (dl, msk, tsk, krm) and fractions (½, 1/2). A per-product conversion (`spantry conversion set ägg "1 st" "60 g"`) links two dimensions in both directions. Without one, combining dimensions is an error, never a guess.

### Cooking and planning

Cooking is recorded as a fact: `spantry cook chili --freeze 4` takes the ingredients from stock (soonest expiry first, through conversions), stores the portions as a `cooked` item in the fridge and the freezer, and records a session that the rotation's "last cooked" is derived from. Ingredients that are not in stock, such as untracked spices, do not stop it; they are reported.

A recipe can leave by-products behind, such as the fat from frying bacon (`--byproduct "½ dl baconfett (condiments)"`). Cooking stores them in the fridge as items of their own, with the expiry of their category, and names the recipes that use them. The category is part of the recipe because a by-product may never have been stored before; a product that is already stored keeps the category it has. From then on a by-product is ordinary stock: the plan favours dishes that use it before it expires, and the shopping list counts it.

A plan meets a demand of portions over some days (`spantry plan new --portions 10`). Cooked portions in stock count first. Then rotation dishes are added a batch at a time in turn, ranked by how many of their ingredients expire within the demand and then by how long ago they were cooked, and portions the fridge cannot keep until they are eaten are marked for the freezer. There is one current plan; planning again replaces it, and cooking a planned dish marks it done.

The shopping list (`spantry shop`) is what the dishes of the current plan that are not cooked yet need beyond the stock. Each dish, in cooking order, claims stock that is still good on its cooking day, converted to the recipe's unit, so stock shared by two dishes counts once. The rest is summed per product and unit and grouped by category. Stock held only in a unit without a conversion is flagged instead of counted.

### HTTP API

`spantry serve` exposes the same capabilities as a JSON API (crate `spantry-http`), the surface the integrations build on. Requests and responses carry amounts, places and dates in the text forms the CLI uses ("500 g", "fridge", "2026-12-24"), so the domain has no serialization code. A user error is a 400 with the reason, an unknown item, recipe or plan a 404, and a store failure a 500 that is logged but not described to the client. One store serves one request at a time.

Agents use the same process over MCP, at `/mcp`. Its tools list the stock, the recipes, the current plan and the shopping list, and make a new plan. Making a plan is the only change an agent can cause: correcting the stock and recording cooking stay with the owner, so a confused agent cannot make the inventory wrong.

Every client has a key of its own, so one can be shut out alone (`spantry client add`, `list`, `remove`). A key is 256 random bits, shown once and stored as a hash. It opens everything, or only `/mcp` when it was made for an agent. There is no way to serve without keys: a key is also what stops a web page in the owner's browser from calling the API. Only `/health` answers without one.

### Storage and hosting

Single user, single home: SQLite in one file, accessed through a repository trait so tests use the real schema on a temporary database. One server process owns the database; the CLI calls the domain directly through the same composition root.

Spantry runs in a container of its own on the home server, and clients reach it over Tailscale with a key each. That is where it starts, not where it stays: Anton does not want to serve customers from his own machine, so Spantry moves to the cloud if it ever gets any. That is far off and depends on Athenus succeeding first, so nothing is built for it now. What makes the move possible is already true: one binary, one database file, no dependence on the home network, and keys instead of a trusted network.

### External systems behind traits

Each external system gets a trait in the domain, named for its intent, with the implementation in its own crate:

| Trait | First implementation | Later |
|---|---|---|
| `Store` (inventory, recipes, plans) | SQLite | |
| `ReceiptReader` (photo to purchased lines) | Claude | |
| `PurchaseSource` (pull recent purchases) | ICA, unofficial | Other chains if they open up |
| `Calendar` (meal demand in, cooking tasks and menus out) | Athenus | |
| `Clock` | System clock | Fixed clock in tests |

### Receipts

A photo of a receipt goes to Claude, which answers with the lines. Claude Haiku reads first. The prices must sum to the printed total; when they do not, Claude Sonnet reads the same photo, and when that does not add up either, all food on the receipt waits for the owner. In a trial with two made-up receipts, both models read all 25 lines right, so the cheap one goes first and the sum decides. The photo is sent to Anthropic and not kept by Spantry.

Food that is already a product in Spantry goes straight into the inventory. A line of unknown food waits with a suggestion, and the owner accepts, corrects or skips it. Spantry remembers the answer for the text the shop printed: the product, where it is kept, and what a pack holds when the owner had to say so. The same text is then never asked about again. The alternative was to confirm every line of every receipt, which is safer and too much work to keep doing.

Sending the same photo again, or another photo with the same time and total, changes nothing.

### Crate layout

```
crates/
  spantry-domain/   types, rules, planning; traits for every external system
  spantry-sqlite/   Store implementation and migrations
  spantry-claude/   ReceiptReader implementation, with the prompt
  spantry-http/     axum JSON API and the MCP endpoint for agents, thin surfaces like the CLI
  spantry-cli/      clap binary and composition root; `spantry serve` runs the API
```

Further adapter crates (ICA, Athenus) are added when their step starts, not before.

### Tooling

- Rust stable, edition 2024, pinned in `mise.toml`.
- Format check, clippy with warnings as errors, and tests in CI on every PR; the exact commands are in `.github/workflows/ci.yml` and `CLAUDE.md`.
- Libraries: `serde`, `thiserror` for the error hierarchy, `tracing` for logs, `clap` for the CLI, `axum` and `tokio` for the server, `rusqlite` with bundled SQLite for storage (synchronous and simple for a single-user store; numbered SQL migrations tracked by `user_version`), `chrono` for dates (the most established choice).

## Steps

Each step is a usable vertical slice, verified and merged before the next starts.

### 5. Deployment

What is left is the installation in the container, by whoever runs the home server; [infra/README.md](../infra/README.md) is the guide. Spantry is then checked from another machine on the tailnet.

### 6. Ingress from purchases

Receipt photos work for every store. What remains there is a check against real receipts, once the service has its API key: how often the sum fails, and which lines come out wrong.

Then the ICA purchase history as a second source behind `PurchaseSource`, accepted as fragile: when it breaks, photos still work.

### 7. Athenus integration

Read meal demand from the Athenus meals feed (workdays, evenings away, guests) instead of entering it by hand, and write cooking back as flexible tasks. Dinner parties: a menu in Spantry, written to Athenus on the party's event. It goes through the integration system that Athenus is building, as an ordinary connector with no special status. [athenus-contract.md](athenus-contract.md) says what Spantry wants to exchange. Building starts when the questions at its end are answered.

### 8. Speech and sensors

The domain commands exist: `spantry ate <product> [amount]` (`POST /products/{name}/eat`) eats one portion, or the amount given, from the product's items soonest expiry first, and refuses with nothing changed when the stock holds less. `spantry took-out <product> [--from place]` (`POST /products/{name}/take-out`) removes the soonest-expiring whole item. What remains is on the other side: the home speech system calls these routes, and door sensors via Home Assistant mark the start of a removal. Spantry does not do speech recognition itself.

### 9. Agents

The MCP endpoint gives an agent the stock, the plan and the shopping list. What remains is ordering. What a delivered order brings enters the inventory through its receipt.

Anton's agent connects to both Spantry and Mathem, fills the cart from the shopping list, and he pays ([ordering.md](ordering.md)). That can be tried as soon as Spantry is installed.

A survey in December 2026 found no Swedish grocer that lets software check out, so payment always stays with a person. Mathem's official MCP server (mathem.se/mcp) offers product search, the cart and delivery slots. ICA has no ordering API, not even an unofficial one. For Willys, the unofficial tools willys-agent and willys-mcp keep the owner's personnummer and password in plain configuration and depend on a private API, so they are not used.

Building Mathem into Spantry, so that an order starts by itself when food runs low, is the alternative if starting the agent becomes a nuisance. It means a `GroceryOrder` trait, a mapping from products to Mathem's, and Mathem's developer terms, which include a published privacy policy.

## Open questions

- Athenus: how its integration system works, as the numbered questions at the end of [athenus-contract.md](athenus-contract.md). Needed before step 7.
