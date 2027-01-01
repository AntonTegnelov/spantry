CREATE TABLE receipts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    -- The SHA-256 of the photo, so that sending it again changes nothing. The
    -- photo itself is not kept.
    photo TEXT NOT NULL UNIQUE,
    shop TEXT,
    -- As printed: YYYY-MM-DDTHH:MM.
    bought_at TEXT,
    total_ore INTEGER NOT NULL,
    adds_up INTEGER NOT NULL CHECK (adds_up IN (0, 1))
) STRICT;

CREATE TABLE receipt_lines (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    receipt INTEGER NOT NULL REFERENCES receipts (id) ON DELETE CASCADE,
    printed TEXT NOT NULL,
    price_ore INTEGER NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('stocked', 'waiting', 'skipped')),
    -- What is suggested while the line waits, and what was stored once it is stocked.
    product TEXT,
    category TEXT,
    count INTEGER NOT NULL CHECK (count > 0),
    unit TEXT CHECK (unit IN ('g', 'ml', 'st')),
    thousandths INTEGER CHECK (thousandths > 0),
    location TEXT CHECK (location IN ('fridge', 'freezer', 'pantry')),
    CHECK ((unit IS NULL) = (thousandths IS NULL))
) STRICT;

CREATE INDEX receipt_lines_by_receipt ON receipt_lines (receipt);

-- What the owner has said a printed text means: a product, or nothing to keep.
CREATE TABLE receipt_meanings (
    printed TEXT PRIMARY KEY,
    product TEXT,
    location TEXT CHECK (location IN ('fridge', 'freezer', 'pantry')),
    -- What one pack holds, when the owner has said so.
    unit TEXT CHECK (unit IN ('g', 'ml', 'st')),
    thousandths INTEGER CHECK (thousandths > 0),
    CHECK ((product IS NULL) = (location IS NULL)),
    CHECK ((unit IS NULL) = (thousandths IS NULL))
) STRICT;
