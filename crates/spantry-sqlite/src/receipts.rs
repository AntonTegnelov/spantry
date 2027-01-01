//! The receipt tables.

use std::num::NonZeroU32;

use chrono::NaiveDateTime;
use rusqlite::{OptionalExtension, Row, params};
use spantry_domain::expiry::Location;
use spantry_domain::inventory::{Category, ProductName, StoreError};
use spantry_domain::quantity::Quantity;
use spantry_domain::receipt::{
    Entry, Line, LineId, LineState, Meaning, NewReceipt, Ore, PhotoHash, Printed, Receipt,
    ReceiptId, ReceiptStore,
};

use crate::{SqliteStore, boxed, corrupt, location, name, quantity, thousandths};

/// How the time on a receipt is stored: to the minute, as it is printed.
const MINUTE: &str = "%Y-%m-%dT%H:%M";

const LINE_COLUMNS: &str = "id, printed, price_ore, state, product, category, unit, thousandths, location, receipt, count \
     FROM receipt_lines";

/// The product, location, unit and thousandths of one `receipt_meanings` row.
type MeaningRow = (Option<String>, Option<String>, Option<String>, Option<i64>);

/// The raw columns of one `receipt_lines` row.
struct LineRow {
    id: i64,
    printed: String,
    price_ore: i64,
    state: String,
    product: Option<String>,
    category: Option<String>,
    unit: Option<String>,
    thousandths: Option<i64>,
    location: Option<String>,
    receipt: i64,
    count: u32,
}

/// An amount stored in two columns that are empty together.
fn amount(unit: Option<String>, thousandths: Option<i64>) -> Result<Option<Quantity>, StoreError> {
    unit.zip(thousandths)
        .map(|(unit, thousandths)| quantity(&unit, thousandths))
        .transpose()
}

impl LineRow {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(LineRow {
            id: row.get(0)?,
            printed: row.get(1)?,
            price_ore: row.get(2)?,
            state: row.get(3)?,
            product: row.get(4)?,
            category: row.get(5)?,
            unit: row.get(6)?,
            thousandths: row.get(7)?,
            location: row.get(8)?,
            receipt: row.get(9)?,
            count: row.get(10)?,
        })
    }

    fn into_line(self) -> Result<Line, StoreError> {
        Ok(Line {
            id: LineId(self.id),
            receipt: ReceiptId(self.receipt),
            entry: Entry {
                printed: name("printed", &self.printed, Printed::new)?,
                price: Ore(self.price_ore),
                state: LineState::named(&self.state)
                    .ok_or_else(|| corrupt("state", &self.state))?,
                product: self
                    .product
                    .map(|text| name("product", &text, ProductName::new))
                    .transpose()?,
                category: self
                    .category
                    .map(|text| name("category", &text, Category::new))
                    .transpose()?,
                count: NonZeroU32::new(self.count).ok_or_else(|| corrupt("count", &self.count))?,
                quantity: amount(self.unit, self.thousandths)?,
                location: self.location.as_deref().map(location).transpose()?,
            },
        })
    }
}

impl SqliteStore {
    fn write_line(&self, receipt: ReceiptId, entry: &Entry) -> Result<(), StoreError> {
        self.connection
            .execute(
                "INSERT INTO receipt_lines \
                 (receipt, printed, price_ore, state, product, category, unit, thousandths, location, \
                 count) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    receipt.0,
                    entry.printed.as_str(),
                    entry.price.0,
                    entry.state.name(),
                    entry.product.as_ref().map(ProductName::as_str),
                    entry.category.as_ref().map(Category::as_str),
                    entry.quantity.map(|q| q.dimension().base_unit()),
                    entry.quantity.map(thousandths).transpose()?,
                    entry.location.map(Location::name),
                    entry.count.get(),
                ],
            )
            .map_err(boxed)?;
        Ok(())
    }

    fn read_lines(
        &self,
        filter: &str,
        value: impl rusqlite::ToSql,
    ) -> Result<Vec<Line>, StoreError> {
        let mut statement = self
            .connection
            .prepare(&format!(
                "SELECT {LINE_COLUMNS} WHERE {filter} = ?1 ORDER BY id"
            ))
            .map_err(boxed)?;
        let rows = statement
            .query_map(params![value], LineRow::read)
            .map_err(boxed)?;
        rows.map(|row| row.map_err(boxed)?.into_line()).collect()
    }
}

impl ReceiptStore for SqliteStore {
    fn insert_receipt(&self, receipt: &NewReceipt) -> Result<ReceiptId, StoreError> {
        self.in_savepoint(|| {
            self.connection
                .execute(
                    "INSERT INTO receipts (photo, shop, bought_at, total_ore, adds_up) \
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        receipt.photo.as_str(),
                        receipt.shop,
                        receipt.bought_at.map(|at| at.format(MINUTE).to_string()),
                        receipt.total.0,
                        receipt.adds_up
                    ],
                )
                .map_err(boxed)?;
            let id = ReceiptId(self.connection.last_insert_rowid());
            for entry in &receipt.entries {
                self.write_line(id, entry)?;
            }
            Ok(id)
        })
    }

    fn receipt(&self, id: ReceiptId) -> Result<Option<Receipt>, StoreError> {
        let header: Option<(Option<String>, Option<String>, i64, bool)> = self
            .connection
            .query_row(
                "SELECT shop, bought_at, total_ore, adds_up FROM receipts WHERE id = ?1",
                params![id.0],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()
            .map_err(boxed)?;
        let Some((shop, bought_at, total, adds_up)) = header else {
            return Ok(None);
        };
        let bought_at = bought_at
            .map(|text| {
                NaiveDateTime::parse_from_str(&text, MINUTE)
                    .map_err(|_| corrupt("bought_at", &text))
            })
            .transpose()?;
        Ok(Some(Receipt {
            id,
            shop,
            bought_at,
            total: Ore(total),
            adds_up,
            lines: self.read_lines("receipt", id.0)?,
        }))
    }

    fn receipt_of(&self, photo: &PhotoHash) -> Result<Option<ReceiptId>, StoreError> {
        self.connection
            .query_row(
                "SELECT id FROM receipts WHERE photo = ?1",
                params![photo.as_str()],
                |row| row.get(0).map(ReceiptId),
            )
            .optional()
            .map_err(boxed)
    }

    fn receipt_from(
        &self,
        bought_at: NaiveDateTime,
        total: Ore,
    ) -> Result<Option<ReceiptId>, StoreError> {
        self.connection
            .query_row(
                "SELECT id FROM receipts WHERE bought_at = ?1 AND total_ore = ?2",
                params![bought_at.format(MINUTE).to_string(), total.0],
                |row| row.get(0).map(ReceiptId),
            )
            .optional()
            .map_err(boxed)
    }

    fn line(&self, id: LineId) -> Result<Option<Line>, StoreError> {
        Ok(self.read_lines("id", id.0)?.pop())
    }

    fn lines(&self, state: LineState) -> Result<Vec<Line>, StoreError> {
        self.read_lines("state", state.name())
    }

    fn update_line(&self, line: &Line) -> Result<(), StoreError> {
        let entry = &line.entry;
        self.connection
            .execute(
                "UPDATE receipt_lines SET state = ?2, product = ?3, category = ?4, unit = ?5, \
                 thousandths = ?6, location = ?7 WHERE id = ?1",
                params![
                    line.id.0,
                    entry.state.name(),
                    entry.product.as_ref().map(ProductName::as_str),
                    entry.category.as_ref().map(Category::as_str),
                    entry.quantity.map(|q| q.dimension().base_unit()),
                    entry.quantity.map(thousandths).transpose()?,
                    entry.location.map(Location::name),
                ],
            )
            .map_err(boxed)?;
        Ok(())
    }

    fn meaning(&self, printed: &Printed) -> Result<Option<Meaning>, StoreError> {
        let row: Option<MeaningRow> = self
            .connection
            .query_row(
                "SELECT product, location, unit, thousandths FROM receipt_meanings \
                 WHERE printed = ?1",
                params![printed.as_str()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()
            .map_err(boxed)?;
        let Some((product, place, unit, thousandths)) = row else {
            return Ok(None);
        };
        Ok(Some(match product.zip(place) {
            Some((product, place)) => Meaning::Product {
                product: name("product", &product, ProductName::new)?,
                location: location(&place)?,
                pack: amount(unit, thousandths)?,
            },
            None => Meaning::Nothing,
        }))
    }

    fn set_meaning(&self, printed: &Printed, meaning: &Meaning) -> Result<(), StoreError> {
        let (product, place, pack) = match meaning {
            Meaning::Product {
                product,
                location,
                pack,
            } => (Some(product.as_str()), Some(location.name()), *pack),
            Meaning::Nothing => (None, None, None),
        };
        self.connection
            .execute(
                "INSERT INTO receipt_meanings (printed, product, location, unit, thousandths) \
                 VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT (printed) DO UPDATE SET \
                 product = excluded.product, location = excluded.location, \
                 unit = excluded.unit, thousandths = excluded.thousandths",
                params![
                    printed.as_str(),
                    product,
                    place,
                    pack.map(|q| q.dimension().base_unit()),
                    pack.map(thousandths).transpose()?,
                ],
            )
            .map_err(boxed)?;
        Ok(())
    }
}
