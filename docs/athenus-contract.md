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
- `eaters` counts everyone eating that meal, the household included.
- Every lunch and dinner in the period is returned, `away` ones too, so a missing meal is an error rather than "no demand".

Spantry keeps the demand per day. Its `Demand` today holds one number of portions spread evenly over the days, which is wrong when the week is uneven (away at the start, everyone home at the end): portions would count as eaten on days nobody is home and stay in the fridge too long. In step 7, `Demand` becomes portions per date, the sum of `eaters` over the `packed` and `home` meals of that date, and the planner's stock coverage and freezer split use those dates. `party` meals are planned with the party (section 3), and `away` meals need nothing. Breakfast is left out until Spantry plans breakfasts.

Athenus works out `kind` and `eaters` from what it knows: workdays, travel, guests. Spantry never reads raw calendar events.

## 2. Cooking sessions: Spantry writes to Athenus

When a plan is saved, Spantry puts each planned cooking into the calendar, so cooking time is visible and blocks other plans.

```
PUT /external-events/spantry/{key}
DELETE /external-events/spantry/{key}
GET /external-events/spantry
```

```json
{
  "date": "2026-12-15",
  "title": "Cook chili ×2",
  "details": "12 portions, 6 to the freezer"
}
```

- Keys:
  - a planned cooking that is not done yet has the key `plan-{recipe}-{date}`. Planning again gives the same key to the same dish on the same day, so its event is updated, not deleted and created again;
  - a cooking that happened has the key `cooked-{session}`, after Spantry's cooking session. These events are history and are never deleted by a new plan.
- Spantry syncs by reconciling the full set: after every plan change and every cooking, it reads the keys it has in Athenus (`GET`), writes every event it wants with `PUT`, and deletes every `plan-` key it no longer wants. A failed sync is finished by the next one, because the next one compares the whole set again; Spantry needs no record of what it wrote.
- Spantry gives a date, not a time. Athenus places the event where it fits, or as an all-day item.
- A link from the event to Spantry is left out until Spantry has a page for people and is reachable from a phone (the hosting decision in step 5).

## 3. Dinner parties: linked both ways

A dinner party is an Athenus event. Spantry keeps the menu for it, keyed by the Athenus event id.

- Athenus shows the menu by asking Spantry: `GET /parties/{event}` returns the dishes for that party, or 404 when no menu has been made yet.
- Spantry learns of the party through the `party` meals in section 1, with the event id and the number of eaters.
- The party's dishes join the current plan, so the one shopping list covers both and stock shared by the weekly dishes and the party is counted once.
- Planning the menu is Spantry work. Choosing the date and the guests is Athenus work.

## Authentication and reachability

Each side calls the other over HTTP inside the home network, with a bearer token per direction stored in each project's vault. This waits on the hosting decision in step 5. Spantry currently listens on localhost only.

## Failure

- `spantry plan new --portions N` keeps working and overrides the calendar. Without `--portions`, the demand comes from Athenus; if Athenus cannot be reached, planning is refused with an error that says so and suggests `--portions`. It never reuses an earlier number.
- A failed sync of cooking events never blocks planning or cooking; the next sync finishes it (section 2).

## Open questions

- Does Athenus already have a notion of meals, or only of presence (who is home when)? If only presence, should Athenus or Spantry turn presence into meals?
- Should a planned cooking get a time of day, and who picks it?
- Are guests counted per meal (`eaters`), or does Spantry need to know who they are (for example, allergies)?
- Who calls whom when the calendar changes after a plan is made: does Athenus notify Spantry, or does Spantry re-read demand when asked?
