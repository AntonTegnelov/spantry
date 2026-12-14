CREATE TABLE sessions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    recipe TEXT NOT NULL,
    cooked_on TEXT NOT NULL,
    batches INTEGER NOT NULL CHECK (batches > 0),
    portions INTEGER NOT NULL CHECK (portions > 0)
) STRICT;

CREATE INDEX sessions_by_recipe ON sessions (recipe, cooked_on);

-- The current plan; there is at most one, with id 1.
CREATE TABLE plan (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    start TEXT NOT NULL,
    days INTEGER NOT NULL CHECK (days > 0),
    portions INTEGER NOT NULL CHECK (portions >= 0),
    from_stock INTEGER NOT NULL CHECK (from_stock >= 0)
) STRICT;

CREATE TABLE planned_cooking (
    position INTEGER PRIMARY KEY,
    recipe TEXT NOT NULL,
    cook_on TEXT NOT NULL,
    batches INTEGER NOT NULL CHECK (batches > 0),
    portions INTEGER NOT NULL CHECK (portions > 0),
    freeze INTEGER NOT NULL CHECK (freeze >= 0 AND freeze <= portions),
    batches_cooked INTEGER NOT NULL CHECK (batches_cooked >= 0 AND batches_cooked <= batches)
) STRICT;
