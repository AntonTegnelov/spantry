-- Amounts move from whole base units to thousandths of them.
ALTER TABLE items RENAME COLUMN amount TO thousandths;
UPDATE items SET thousandths = thousandths * 1000;
