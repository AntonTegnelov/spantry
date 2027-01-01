# Spantry

Spantry tracks the food in the home and plans what to cook with it: inventory with expiry, recipes, a rotation of batch-cooked dishes, the meal plan and the shopping list. It works together with Athenus, which owns the calendar.

It is being rebuilt in Rust from scratch. The goals are in [docs/vision.md](docs/vision.md) and the build order in [docs/plan.md](docs/plan.md). The earlier Java implementation is kept on the `old-java-backup` branch.

## Development

The Rust toolchain is pinned in `mise.toml`. With [mise](https://mise.jdx.dev) installed, `mise install` sets it up and `mise exec -- cargo test --workspace --locked` runs the tests. [CLAUDE.md](CLAUDE.md) lists the full set of checks.

## Usage

```
spantry add mjölk "1,5 l" --category dairy --best-before 2026-12-20
spantry add köttfärs 500g --category meat --in frys
spantry list
spantry eat 1 "2 dl"
spantry ate chili
spantry took-out smör --from freezer
spantry receipt read receipt.jpg
spantry receipt waiting
spantry receipt accept 12 --product fetaost --category cheese
spantry shelf-life list
spantry conversion set ägg "1 st" "60 g"
spantry recipe add chili -p 6 -t batch -i "500 g köttfärs" -i "2 st gul lök" -i "½ tsk salt"
spantry recipe add "bacon och ägg" -p 2 -t solo -i "140 g bacon" -b "½ dl baconfett (condiments)"
spantry rotation add chili
spantry plan new --portions 10
spantry shop
spantry cook chili --freeze 4
```

The same capabilities are available as a JSON API:

```
spantry serve --listen 127.0.0.1:7878 &
KEY=$(spantry client add laptop)
curl -X POST localhost:7878/items -H "authorization: Bearer $KEY" -H 'content-type: application/json' \
  -d '{"product": "mjölk", "quantity": "1,5 l", "category": "dairy"}'
curl -H "authorization: Bearer $KEY" localhost:7878/shopping-list
```

Reading a receipt sends its photo to Claude and needs `ANTHROPIC_API_KEY`. Food that Spantry knows is stored at once. A line it does not know waits to be accepted or skipped, and the same text is recognised the next time. Over the API, the photo itself is the body of `POST /receipts`.

The routes are listed in `crates/spantry-http/src/routes.rs` and `receipts.rs`. Eating all of an item is `POST /items/{id}/eat` with the body `{}`.

The server also speaks MCP at `/mcp`, so an agent can read the stock, the recipes and the shopping list, and make a plan. Its key, made with `spantry client add claude --agent`, opens nothing else. [docs/ordering.md](docs/ordering.md) describes ordering groceries with it.

[infra/README.md](infra/README.md) describes running Spantry as a service.

`spantry --help` lists every command. The database lives in the XDG data directory unless `--db` or `SPANTRY_DB` points elsewhere.
