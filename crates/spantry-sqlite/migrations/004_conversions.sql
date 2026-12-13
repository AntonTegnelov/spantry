CREATE TABLE conversions (
    product TEXT NOT NULL,
    from_unit TEXT NOT NULL CHECK (from_unit IN ('g', 'ml', 'st')),
    from_thousandths INTEGER NOT NULL CHECK (from_thousandths > 0),
    to_unit TEXT NOT NULL CHECK (to_unit IN ('g', 'ml', 'st')),
    to_thousandths INTEGER NOT NULL CHECK (to_thousandths > 0),
    CHECK (from_unit <> to_unit),
    PRIMARY KEY (product, from_unit, to_unit)
) STRICT;
