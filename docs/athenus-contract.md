# Athenus contract (proposal)

Status: a proposal, not agreed. It joins what Spantry asked of Athenus with what Athenus asked of Spantry, and Anton has not approved it. Step 7 of [plan.md](plan.md) starts once Anton and the Athenus side have settled it. The field names below are Spantry's suggestion; Athenus owns its API, and Spantry adapts behind its `Calendar` trait.

## The split

Athenus owns time and demand: who is home, which meals are needed, and when there is a dinner party. Spantry owns food: what is in stock, what to cook, and what to buy. Neither stores the other's data beyond what this contract hands over.

## The trust boundary

Athenus and Spantry are separate apps, and this link sets the pattern for later integrations, some with apps Anton does not control. So each side assumes the other may one day be compromised, and the link gives each side only what the feature needs.

- **One direction of calls.** Spantry calls Athenus. Athenus never calls Spantry, holds no Spantry credential, and Spantry exposes nothing to it.
- **One token.** Athenus issues Spantry one token, kept in Spantry's vault. It can do exactly two things: read the meals feed, and write items into the one calendar Athenus made for that token. It cannot read raw events, other calendars, names, or anything else.
- **Aggregates only.** The feed carries counts and kinds per meal, never names, guest lists, places or event titles.

What each side can read and write in the other:

| | Reads | Writes |
|---|---|---|
| Spantry in Athenus | The meals feed: per date and meal, the kind, the number of eaters, the meal time, a party's opaque id, and how far ahead the feed is firm. | Cooking tasks and party menus, in its own calendar only, and withdrawals of its own items. |
| Athenus in Spantry | Nothing. | Nothing. |

The worst a compromised Spantry can do to Athenus, through the token:

- flood its own calendar with tasks that crowd the week Athenus plans around;
- put misleading text in task titles and menus, which Anton reads;
- withdraw its own items;
- learn, from the feed, the household's daily schedule for the firm days: when meals are eaten, which lunches are packed (workdays), and which days nobody eats at home. Together these say when the home is empty.

It cannot read, change or delete any other calendar, event or person in Athenus. What Athenus should do so that this stays the worst: cap the number and size of items per token, show integration text as plain text (no links or markup), let a flexible task never move a fixed event, keep the feed to the days ahead with no history, and remove a token's calendar at once when the token is revoked.

The worst a compromised Athenus can do to Spantry, through the feed:

- lie about demand, so Spantry plans and lists the wrong amounts of food;
- stop answering, so planning from the calendar is refused (`--portions` still works);
- send a malformed or oversized payload.

It cannot read or change Spantry's inventory, recipes or plans. What Spantry does so that this stays the worst: it parses the feed strictly into typed values and rejects the whole payload when anything is wrong (a missing meal, an unknown kind, an implausible eater count, an oversized body or id); it follows no redirects; it shows the party id to nobody and uses it only as a key; and no shopping list or order is acted on without Anton confirming it. Ordering (step 9) stays behind that confirmation for this reason.

## 1. Meals feed: Spantry reads from Athenus

Spantry reads the feed when it makes a plan or shows one. It does not poll on a timer; reading when the answer is needed gives the current truth without a scheduler.

```json
{
  "version": 1,
  "firm_until": "2026-12-21",
  "meals": [
    {"date": "2026-12-15", "meal": "lunch", "time": "12:00", "kind": "packed", "eaters": 1},
    {"date": "2026-12-15", "meal": "dinner", "time": "18:00", "kind": "home", "eaters": 2},
    {"date": "2026-12-16", "meal": "dinner", "time": "18:00", "kind": "away", "eaters": 0},
    {"date": "2026-12-19", "meal": "dinner", "time": "19:00", "kind": "party", "eaters": 8, "event": "evt_123"}
  ]
}
```

- `version` is the payload version. Spantry refuses a version it does not know, with an error that names it, rather than guessing at the fields.
- `firm_until` is the last date Athenus has made firm. Spantry plans and shops only for meals up to and including that date; later meals are not planned yet.
- `meal` is `breakfast`, `lunch` or `dinner`. `time` is when the meal is eaten, local time; Spantry uses it as the latest time the cooking for that meal can finish.
- `kind` says how the meal is met:
  - `packed`: a matlåda, eaten away from home;
  - `home`: an ordinary meal at home;
  - `away`: eaten elsewhere, no food needed;
  - `party`: a dinner party; `event` is an opaque id, stable for the life of the party.
- `eaters` counts everyone eating that meal, guests included. Counts only: allergies or diets for a party are entered in Spantry with the menu, not taken from Athenus.
- Every lunch and dinner from the next meal not yet eaten to `firm_until` is in the feed, `away` ones too, so a missing meal is an error rather than "no demand". Dates and times are local time in Europe/Stockholm, for both sides.

Athenus works out `kind` and `eaters` from what it knows (workdays, travel, guests). Spantry never sees the events behind them.

Spantry keeps demand per meal. Its `Demand` today holds one number of portions spread evenly over the days, which is wrong when the week is uneven: portions would count as eaten on days nobody is home. In step 7, `Demand` becomes portions per date and meal: the `eaters` of the `packed` and `home` meals. `party` meals are planned with the party's menu (section 3), and `away` meals need nothing. Breakfast is left out until Spantry plans breakfasts.

When the feed changes after a plan was made, Spantry shows the plan as out of date with what changed, and Anton decides whether to plan again. It does not plan again by itself.

## 2. Cooking tasks: Spantry writes to Athenus

When a plan is saved, each planned cooking goes to Athenus through the integration API (`POST /v1/ingest`) as a flexible task, which Athenus places around the rest of the week.

```json
{
  "key": "cook-chili-2026-12-15",
  "kind": "task",
  "title": "Cook chili ×2",
  "details": "12 portions, 6 to the freezer",
  "duration_minutes": 90,
  "not_before": "2026-12-14T17:00",
  "latest_by": "2026-12-15T18:00"
}
```

- `key` is stable: the same dish planned for the same meal gives the same key, so a resend replaces the task instead of adding a second one.
- `duration_minutes` is the hands-on time of the recipe times the batches. Spantry recipes do not carry a time yet; step 7 adds one.
- `latest_by` is the `time` of the first meal the cooking feeds. `not_before` is optional: when ingredients still have to be bought, it is when the shopping is expected to be home.
- When a cooking is done or drops out of the plan, Spantry withdraws its task.
- Spantry syncs by sending its whole wanted set after every plan change and every cooking. The wanted set includes the party menus (section 3), so a sync reads the feed first; when the feed cannot be read, the sync is skipped rather than sent without the parties. A failed or skipped sync is finished by the next one.

That last point needs one thing from Athenus: either the ingest call replaces the whole set of items in the token's calendar, or the token can list the keys it has written. With neither, Spantry would have to keep its own record of what Athenus holds, which drifts. A full replace is the simpler of the two.

## 3. Dinner parties

A dinner party is an Athenus event. Spantry learns of it from a `party` meal in the feed, with its id and number of eaters. Spantry keeps the menu, and the party's dishes join the current plan, so one shopping list covers both and shared stock is counted once.

Because Athenus never calls out, Spantry writes the menu into Athenus, hung on the party's id:

```json
{
  "key": "menu-evt_123",
  "kind": "menu",
  "event": "evt_123",
  "title": "Menu",
  "details": "Toast Skagen\nOxfilé med potatisgratäng\nChokladfondant"
}
```

Athenus shows it with the party. Spantry rewrites it whenever the menu changes, and withdraws it when the menu is removed or the party leaves the feed. The cooking for a party goes in as tasks like any other cooking (section 2).

## Reachability

Spantry needs a network path to Athenus's ingest API and meals feed, and Athenus needs none to Spantry. This waits on the hosting decision in step 5.

## Failure

- `spantry plan new --portions N` keeps working without Athenus. Without `--portions`, the demand comes from the feed; if Athenus cannot be reached or the feed is refused, planning fails with an error that says why and suggests `--portions`. It never reuses an earlier feed.
- A failed sync of tasks or menus never blocks planning or cooking; the next sync finishes it.

## Open questions for Athenus

- Ingest: does a call replace the token's whole set, or can the token list its keys (section 2)? What does a withdraw look like, and does ingest take a batch?
- Does ingest take a `menu` item hung on an event id, or should the menu go in some other way?
- The feed: is it read with the same token as ingest, or through its own address? Which route and format, given that it follows Athenus's other feeds?
- Can the feed carry `time` per meal? Spantry needs it for `latest_by`.
- How far ahead is the feed usually firm? A weekly plan needs about seven days.
- Should a finished cooking stay in the calendar as done, rather than be withdrawn?
