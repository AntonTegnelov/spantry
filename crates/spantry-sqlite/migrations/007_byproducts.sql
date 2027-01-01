CREATE TABLE byproducts (
    recipe TEXT NOT NULL REFERENCES recipes (name) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    product TEXT NOT NULL,
    category TEXT NOT NULL,
    unit TEXT NOT NULL CHECK (unit IN ('g', 'ml', 'st')),
    thousandths INTEGER NOT NULL CHECK (thousandths > 0),
    PRIMARY KEY (recipe, position),
    UNIQUE (recipe, product)
) STRICT;
