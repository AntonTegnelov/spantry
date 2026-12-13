CREATE TABLE recipes (
    name TEXT PRIMARY KEY,
    portions INTEGER NOT NULL CHECK (portions > 0)
) STRICT;

CREATE TABLE recipe_tags (
    recipe TEXT NOT NULL REFERENCES recipes (name) ON DELETE CASCADE,
    tag TEXT NOT NULL CHECK (tag IN ('batch', 'solo', 'party')),
    PRIMARY KEY (recipe, tag)
) STRICT;

CREATE TABLE ingredients (
    recipe TEXT NOT NULL REFERENCES recipes (name) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    product TEXT NOT NULL,
    unit TEXT NOT NULL CHECK (unit IN ('g', 'ml', 'st')),
    thousandths INTEGER NOT NULL CHECK (thousandths > 0),
    PRIMARY KEY (recipe, position),
    UNIQUE (recipe, product)
) STRICT;

CREATE TABLE rotation (
    recipe TEXT PRIMARY KEY REFERENCES recipes (name) ON DELETE CASCADE
) STRICT;
