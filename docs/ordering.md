# Ordering groceries with an agent

Anton's agent, such as Claude Code, connects to two servers: Spantry, for what is missing, and Mathem, for the cart. Spantry has no Mathem code and never sees the Mathem account. The agent fills the cart and picks a delivery time; Anton reviews the cart and pays in Mathem's shop, because Mathem's server offers no checkout.

When the groceries arrive, a photo or screenshot of the receipt puts them into the inventory (`spantry receipt read`).

## Connect

Spantry needs a key made with `spantry-admin client add claude --agent` (see [infra/README.md](../infra/README.md)). Mathem asks for a login in the browser the first time, and the access can be revoked there under Privacy & security.

```
claude mcp add --transport http spantry https://<container>.<tailnet>.ts.net/mcp --header "Authorization: Bearer <key>"
claude mcp add --transport http mathem https://www.mathem.se/mcp
```

An agent that runs in a provider's cloud, such as claude.ai in the browser, cannot reach Spantry, which answers only on the tailnet.

## Order

Ask for it in plain words, for example: "Put what Spantry says we need in my Mathem cart, and suggest a delivery time when I am home."

- The shopping list gives amounts, such as 300 g. The agent picks packs that cover them, and says what it could not find.
- Mathem delivers to the home. Its delivery page says groceries are not left outside apartment doors, so someone has to be home.
- Mathem's terms do not allow combining its account data with other grocers' to build profiles or compare prices. Ask the agent to fill the cart, not to compare it with receipts from elsewhere.
