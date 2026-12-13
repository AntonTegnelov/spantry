CREATE TABLE products (
    name TEXT PRIMARY KEY,
    category TEXT NOT NULL
) STRICT;

CREATE TABLE items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    product TEXT NOT NULL REFERENCES products (name),
    amount INTEGER NOT NULL CHECK (amount > 0),
    unit TEXT NOT NULL CHECK (unit IN ('g', 'ml', 'st')),
    location TEXT NOT NULL CHECK (location IN ('fridge', 'freezer', 'pantry')),
    printed_best_before TEXT,
    opened_on TEXT,
    stored_on TEXT NOT NULL
) STRICT;

CREATE TABLE shelf_life (
    category TEXT NOT NULL,
    location TEXT NOT NULL CHECK (location IN ('fridge', 'freezer', 'pantry')),
    opened INTEGER NOT NULL CHECK (opened IN (0, 1)),
    days INTEGER NOT NULL CHECK (days >= 0),
    PRIMARY KEY (category, location, opened)
) STRICT;
