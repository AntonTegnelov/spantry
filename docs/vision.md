# Spantry vision

Spantry tracks the food in the home and plans what to cook with it. Tracking the fridge on its own is data without much meaning. The value is in the meal planning: the recipes, how, when and what to cook, and how much food is needed for the coming days. The true value is the total integration of everything.

## How the owner cooks

Spantry has to fit all three of these:

- **Batch cooking for the week.** A rotation of dishes cooked in batches and portioned into matlådor for work lunches and dinners.
- **Simple solo meals,** mostly on weekends.
- **Dinner parties.** Elaborate multi-course dinners for friends.

## Split with Athenus

Athenus is the owner's calendar app. The boundary between the two:

- **Athenus owns time and demand:** who is home, which meals are needed, when there is a dinner party.
- **Spantry owns food:** inventory, recipes, the rotation of batch dishes, the meal plan and the shopping list.

Spantry reads the calendar to work out demand and writes cooking back to it as tasks. It does so through the integration system of Athenus, as an ordinary connector with no special status. The calls go one way, from Spantry to Athenus, so a compromised app reaches as little of the other as possible. For example, Athenus knows a dinner party is coming, Spantry plans its menu, and opening that event in the calendar shows what the idea for the dinner is.

## Inventory

- Expiry depends on whether an item is opened or unopened and on where it is stored (fridge, freezer, cupboard).
- Spantry tracks how much of each item is left.
- Inventory is tied to the planned recipes and to the weekly need for matlådor.

## Getting food in (ingress)

- The ICA API. It is unofficial and fragile, not a real public API.
- Photos of receipts from other stores.
- Photos of food, recognised by a large provider's image recognition. No home-built recognition.
- Fridge cameras are rejected as likely inaccurate.

## Getting food out (egress)

- Speech: the owner says what he takes out. No typing in an app.
- Ideally a sensor on the fridge, freezer or cupboard door as the start point.
- Spantry is one consumer of the shared home speech system the owner has planned.

## Integrations

- Mainly Athenus.
- Home Assistant.
- Later: a food agent connected to Spantry (for example over MCP) that fills a grocery cart when supplies run low. The owner reviews it and pays.

## Approach

The whole home system should be as modular as makes sense. Expect trial and error, rebuilding and refactoring.
