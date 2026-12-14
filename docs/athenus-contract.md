# Athenus contract (proposal)

Status: a proposal from the Spantry side, not agreed. Step 7 of [plan.md](plan.md) starts once Anton and the Athenus side have settled it. The Athenus routes below are suggestions; Athenus decides its own API, and Spantry adapts behind its `Calendar` trait.

## The split

Athenus owns time and demand: who is home, which meals are needed, and when there is a dinner party. Spantry owns food: what is in stock, what to cook and when, and what to buy. Neither stores the other's data; each asks the other.

## 1. Meal demand: Spantry reads from Athenus

Spantry asks for the meals needed over a period when it makes a plan.

```
GET /meal-demand?from=2026-12-15&days=7
```

```json
{
  "meals": [
    {"date": "2026-12-15", "meal": "lunch", "kind": "packed", "eaters": 1},
    {"date": "2026-12-15", "meal": "dinner", "kind": "home", "eaters": 2},
    {"date": "2026-12-16", "meal": "dinner", "kind": "away", "eaters": 0},
    {"date": "2026-12-19", "meal": "dinner", "kind": "party", "eaters": 8, "event": "evt_123"}
  ]
}
```

- `meal` is `breakfast`, `lunch` or `dinner`.
- `kind` says how the meal is met:
  - `packed`: a matlåda, eaten away from home;
  - `home`: an ordinary meal at home;
  - `away`: eaten elsewhere, no food needed;
  - `party`: a dinner party, linked to its calendar event.
- `eaters` counts the people eating that meal.

Spantry turns this into its `Demand`. The portions are the sum of `eaters` over the `packed` and `home` meals, because batch dishes cover both. `party` meals are planned separately (section 3), and `away` meals need nothing. Breakfast is left out until Spantry plans breakfasts.

Athenus works out `kind` and `eaters` from what it knows: workdays, travel, guests. Spantry never reads raw calendar events.

## 2. Cooking sessions: Spantry writes to Athenus

When a plan is saved, Spantry puts each planned cooking into the calendar, so cooking time is visible and blocks other plans.

```
PUT /external-events/spantry/{key}
```

```json
{
  "date": "2026-12-15",
  "title": "Cook chili ×2",
  "details": "12 portions, 6 to the freezer",
  "link": "http://spantry.local:7878/plan"
}
```

- `key` is chosen by Spantry and stable for one planned cooking, so writing again updates the event instead of adding a second one.
- When a plan is replaced, Spantry deletes the events of the old plan that the new one does not keep: `DELETE /external-events/spantry/{key}`.
- When a dish is cooked, Spantry updates its event (for example "Cooked chili ×2").
- Spantry gives a date, not a time. Athenus places the event where it fits, or as an all-day item, and may tell Spantry nothing back.

## 3. Dinner parties: linked both ways

A dinner party is an Athenus event. Spantry keeps the menu for it, keyed by the Athenus event id.

- Athenus shows the menu by asking Spantry: `GET /parties/{event}` returns the dishes, the shopping still needed for them, and a link.
- Spantry learns of the party through the `party` meals in section 1, with the event id and the number of eaters.
- Planning the menu is Spantry work. Choosing the date and the guests is Athenus work.

## Authentication and reachability

Each side calls the other over HTTP inside the home network, with a bearer token per direction stored in each project's vault. This waits on the hosting decision in step 5. Spantry currently listens on localhost only.

## Failure

- If Athenus cannot be reached, planning falls back to demand entered by hand (`spantry plan new --portions N`), and says so.
- Writing cooking events is retried on the next plan change. A failed write never blocks planning or cooking.

## Open questions

- Does Athenus already have a notion of meals, or only of presence (who is home when)? If only presence, should Athenus or Spantry turn presence into meals?
- Should a planned cooking get a time of day, and who picks it?
- Are guests counted per meal (`eaters`), or does Spantry need to know who they are (for example, allergies)?
- Who calls whom when the calendar changes after a plan is made: does Athenus notify Spantry, or does Spantry re-read demand when asked?
