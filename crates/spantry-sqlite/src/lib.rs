//! SQLite implementation of the Spantry store.

mod clients;
mod kitchen;
mod receipts;
mod recipes;

use std::path::Path;

use chrono::NaiveDate;
use rusqlite::{Connection, OptionalExtension, Row, params};
use spantry_domain::conversion::Conversion;
use spantry_domain::expiry::{Location, StorageFacts};
use spantry_domain::inventory::{
    Category, EmptyName, Item, ItemId, NewItem, ProductName, ShelfLife, Store, StoreError,
};
use spantry_domain::quantity::{Dimension, Quantity};

/// Schema changes in the order they are applied; `PRAGMA user_version` counts how many ran.
const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/001_inventory.sql"),
    include_str!("../migrations/002_seed_shelf_life.sql"),
    include_str!("../migrations/003_thousandths.sql"),
    include_str!("../migrations/004_conversions.sql"),
    include_str!("../migrations/005_recipes.sql"),
    include_str!("../migrations/006_kitchen.sql"),
    include_str!("../migrations/007_byproducts.sql"),
    include_str!("../migrations/008_clients.sql"),
    include_str!("../migrations/009_receipts.sql"),
];

/// A [`Store`] backed by one SQLite database.
pub struct SqliteStore {
    connection: Connection,
}

impl SqliteStore {
    /// Opens or creates the database file at `path` and brings its schema up to date.
    ///
    /// # Errors
    /// [`StoreError`] when the file cannot be opened or a migration fails.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        Self::migrated(Connection::open(path).map_err(boxed)?)
    }

    /// A fresh database that lives only as long as the returned store.
    ///
    /// # Errors
    /// [`StoreError`] when a migration fails.
    pub fn open_in_memory() -> Result<Self, StoreError> {
        Self::migrated(Connection::open_in_memory().map_err(boxed)?)
    }

    fn migrated(mut connection: Connection) -> Result<Self, StoreError> {
        connection
            .pragma_update(None, "foreign_keys", true)
            .map_err(boxed)?;
        let applied: u32 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(boxed)?;
        for (version, migration) in (1u32..)
            .zip(MIGRATIONS)
            .skip_while(|(version, _)| *version <= applied)
        {
            let transaction = connection.transaction().map_err(boxed)?;
            transaction.execute_batch(migration).map_err(boxed)?;
            transaction
                .pragma_update(None, "user_version", version)
                .map_err(boxed)?;
            transaction.commit().map_err(boxed)?;
        }
        Ok(SqliteStore { connection })
    }
}

impl SqliteStore {
    /// Writes a consistent copy of the database to `path`, replacing a file
    /// that is there only once the copy is complete and sound.
    ///
    /// # Errors
    /// [`StoreError`] when the copy cannot be written or is not sound.
    pub fn copy_to(&self, path: &Path) -> Result<(), StoreError> {
        let mut unfinished = path.as_os_str().to_owned();
        unfinished.push(".unfinished");
        let unfinished = Path::new(&unfinished);
        if unfinished.exists() {
            std::fs::remove_file(unfinished).map_err(boxed)?;
        }
        self.connection
            .execute(
                "VACUUM INTO ?1",
                params![
                    unfinished
                        .to_str()
                        .ok_or_else(|| corrupt("path", &unfinished.display()))?
                ],
            )
            .map_err(boxed)?;
        let verdict: String = Connection::open(unfinished)
            .and_then(|copy| copy.query_row("PRAGMA integrity_check", [], |row| row.get(0)))
            .map_err(boxed)?;
        if verdict != "ok" {
            return Err(corrupt("copy", &verdict));
        }
        std::fs::rename(unfinished, path).map_err(boxed)
    }

    /// Runs `work` inside a savepoint, so that either all of its writes
    /// land or none do. Savepoints nest, so `work` may use others.
    fn in_savepoint<T, E: From<StoreError>>(
        &self,
        work: impl FnOnce() -> Result<T, E>,
    ) -> Result<T, E> {
        self.connection
            .execute_batch("SAVEPOINT spantry")
            .map_err(boxed)?;
        match work() {
            Ok(value) => {
                self.connection
                    .execute_batch("RELEASE spantry")
                    .map_err(boxed)?;
                Ok(value)
            }
            Err(error) => {
                self.connection
                    .execute_batch("ROLLBACK TO spantry; RELEASE spantry")
                    .map_err(boxed)?;
                Err(error)
            }
        }
    }
}

fn boxed(error: impl std::error::Error + Send + Sync + 'static) -> StoreError {
    StoreError(Box::new(error))
}

/// A value read from the database that does not fit the domain's types.
#[derive(Debug, thiserror::Error)]
#[error("corrupt {column} in the database: {value:?}")]
struct CorruptValue {
    column: &'static str,
    value: String,
}

fn corrupt(column: &'static str, value: &impl ToString) -> StoreError {
    boxed(CorruptValue {
        column,
        value: value.to_string(),
    })
}

fn location(text: &str) -> Result<Location, StoreError> {
    text.parse().map_err(|_| corrupt("location", &text))
}

fn date(column: &'static str, text: Option<String>) -> Result<Option<NaiveDate>, StoreError> {
    text.map(|text| text.parse().map_err(|_| corrupt(column, &text)))
        .transpose()
}

fn name<T>(
    column: &'static str,
    text: &str,
    parse: fn(&str) -> Result<T, EmptyName>,
) -> Result<T, StoreError> {
    parse(text).map_err(|_| corrupt(column, &text))
}

/// The raw columns of one `items` row joined with its product's category.
struct ItemRow {
    id: i64,
    product: String,
    category: String,
    thousandths: i64,
    unit: String,
    location: String,
    printed_best_before: Option<String>,
    opened_on: Option<String>,
    stored_on: String,
}

const ITEM_COLUMNS: &str = "items.id, items.product, products.category, items.thousandths, items.unit, \
     items.location, items.printed_best_before, items.opened_on, items.stored_on \
     FROM items JOIN products ON products.name = items.product";

impl ItemRow {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(ItemRow {
            id: row.get(0)?,
            product: row.get(1)?,
            category: row.get(2)?,
            thousandths: row.get(3)?,
            unit: row.get(4)?,
            location: row.get(5)?,
            printed_best_before: row.get(6)?,
            opened_on: row.get(7)?,
            stored_on: row.get(8)?,
        })
    }

    fn into_item(self) -> Result<Item, StoreError> {
        Ok(Item {
            id: ItemId(self.id),
            product: name("product", &self.product, ProductName::new)?,
            category: name("category", &self.category, Category::new)?,
            quantity: quantity(&self.unit, self.thousandths)?,
            facts: StorageFacts {
                location: location(&self.location)?,
                printed_best_before: date("printed_best_before", self.printed_best_before)?,
                opened_on: date("opened_on", self.opened_on)?,
                stored_on: self
                    .stored_on
                    .parse()
                    .map_err(|_| corrupt("stored_on", &self.stored_on))?,
            },
        })
    }
}

fn quantity(unit: &str, thousandths: i64) -> Result<Quantity, StoreError> {
    let dimension = Dimension::from_base_unit(unit).map_err(|_| corrupt("unit", &unit))?;
    let thousandths =
        u64::try_from(thousandths).map_err(|_| corrupt("thousandths", &thousandths))?;
    Ok(Quantity::from_thousandths(dimension, thousandths))
}

fn conversion(from: Quantity, to: Quantity) -> Result<Conversion, StoreError> {
    Conversion::new(from, to).map_err(|_| corrupt("conversions", &format!("{from} = {to}")))
}

/// The raw columns of one `conversions` row.
type ConversionRow = (String, String, i64, String, i64);

fn read_conversion(row: &Row<'_>) -> rusqlite::Result<ConversionRow> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
    ))
}

fn thousandths(quantity: Quantity) -> Result<i64, StoreError> {
    i64::try_from(quantity.thousandths())
        .map_err(|_| corrupt("thousandths", &quantity.thousandths()))
}

impl Store for SqliteStore {
    fn atomically<T, E: From<StoreError>>(
        &self,
        work: impl FnOnce() -> Result<T, E>,
    ) -> Result<T, E> {
        self.in_savepoint(work)
    }

    fn product_category(&self, product: &ProductName) -> Result<Option<Category>, StoreError> {
        let category: Option<String> = self
            .connection
            .query_row(
                "SELECT category FROM products WHERE name = ?1",
                params![product.as_str()],
                |row| row.get(0),
            )
            .optional()
            .map_err(boxed)?;
        category
            .map(|text| name("category", &text, Category::new))
            .transpose()
    }

    fn products(&self) -> Result<Vec<(ProductName, Category)>, StoreError> {
        let mut statement = self
            .connection
            .prepare("SELECT name, category FROM products ORDER BY name")
            .map_err(boxed)?;
        let rows = statement
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(boxed)?;
        rows.map(|row| {
            let (product, category) = row.map_err(boxed)?;
            Ok((
                name("product", &product, ProductName::new)?,
                name("category", &category, Category::new)?,
            ))
        })
        .collect()
    }

    fn save_product(&self, product: &ProductName, category: &Category) -> Result<(), StoreError> {
        self.connection
            .execute(
                "INSERT INTO products (name, category) VALUES (?1, ?2) \
                 ON CONFLICT (name) DO UPDATE SET category = excluded.category",
                params![product.as_str(), category.as_str()],
            )
            .map_err(boxed)?;
        Ok(())
    }

    fn shelf_lives(&self) -> Result<Vec<ShelfLife>, StoreError> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT category, location, opened, days FROM shelf_life \
                 ORDER BY category, location, opened",
            )
            .map_err(boxed)?;
        let rows = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get(2)?,
                    row.get(3)?,
                ))
            })
            .map_err(boxed)?;
        rows.map(|row| {
            let (category, location_text, opened, days) = row.map_err(boxed)?;
            Ok(ShelfLife {
                category: name("category", &category, Category::new)?,
                location: location(&location_text)?,
                opened,
                days,
            })
        })
        .collect()
    }

    fn set_shelf_life(&self, shelf_life: &ShelfLife) -> Result<(), StoreError> {
        self.connection
            .execute(
                "INSERT INTO shelf_life (category, location, opened, days) VALUES (?1, ?2, ?3, ?4) \
                 ON CONFLICT (category, location, opened) DO UPDATE SET days = excluded.days",
                params![
                    shelf_life.category.as_str(),
                    shelf_life.location.name(),
                    shelf_life.opened,
                    shelf_life.days
                ],
            )
            .map_err(boxed)?;
        Ok(())
    }

    fn insert_item(&self, item: &NewItem) -> Result<ItemId, StoreError> {
        self.connection
            .execute(
                "INSERT INTO items \
                 (product, thousandths, unit, location, printed_best_before, opened_on, stored_on) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    item.product.as_str(),
                    thousandths(item.quantity)?,
                    item.quantity.dimension().base_unit(),
                    item.facts.location.name(),
                    item.facts.printed_best_before.map(|d| d.to_string()),
                    item.facts.opened_on.map(|d| d.to_string()),
                    item.facts.stored_on.to_string(),
                ],
            )
            .map_err(boxed)?;
        Ok(ItemId(self.connection.last_insert_rowid()))
    }

    fn item(&self, id: ItemId) -> Result<Option<Item>, StoreError> {
        self.connection
            .query_row(
                &format!("SELECT {ITEM_COLUMNS} WHERE items.id = ?1"),
                params![id.0],
                ItemRow::read,
            )
            .optional()
            .map_err(boxed)?
            .map(ItemRow::into_item)
            .transpose()
    }

    fn items(&self) -> Result<Vec<Item>, StoreError> {
        let mut statement = self
            .connection
            .prepare(&format!("SELECT {ITEM_COLUMNS} ORDER BY items.id"))
            .map_err(boxed)?;
        let rows = statement.query_map([], ItemRow::read).map_err(boxed)?;
        rows.map(|row| row.map_err(boxed)?.into_item()).collect()
    }

    fn update_item(&self, item: &Item) -> Result<(), StoreError> {
        self.connection
            .execute(
                "UPDATE items SET thousandths = ?2, unit = ?3, location = ?4, printed_best_before = ?5, \
                 opened_on = ?6, stored_on = ?7 WHERE id = ?1",
                params![
                    item.id.0,
                    thousandths(item.quantity)?,
                    item.quantity.dimension().base_unit(),
                    item.facts.location.name(),
                    item.facts.printed_best_before.map(|d| d.to_string()),
                    item.facts.opened_on.map(|d| d.to_string()),
                    item.facts.stored_on.to_string(),
                ],
            )
            .map_err(boxed)?;
        Ok(())
    }

    fn remove_item(&self, id: ItemId) -> Result<bool, StoreError> {
        let removed = self
            .connection
            .execute("DELETE FROM items WHERE id = ?1", params![id.0])
            .map_err(boxed)?;
        Ok(removed == 1)
    }

    fn conversions(&self, product: &ProductName) -> Result<Vec<Conversion>, StoreError> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT product, from_unit, from_thousandths, to_unit, to_thousandths \
                 FROM conversions WHERE product = ?1 ORDER BY from_unit, to_unit",
            )
            .map_err(boxed)?;
        let rows = statement
            .query_map(params![product.as_str()], read_conversion)
            .map_err(boxed)?;
        rows.map(|row| {
            let (_, from_unit, from, to_unit, to) = row.map_err(boxed)?;
            conversion(quantity(&from_unit, from)?, quantity(&to_unit, to)?)
        })
        .collect()
    }

    fn all_conversions(&self) -> Result<Vec<(ProductName, Conversion)>, StoreError> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT product, from_unit, from_thousandths, to_unit, to_thousandths \
                 FROM conversions ORDER BY product, from_unit, to_unit",
            )
            .map_err(boxed)?;
        let rows = statement.query_map([], read_conversion).map_err(boxed)?;
        rows.map(|row| {
            let (product, from_unit, from, to_unit, to) = row.map_err(boxed)?;
            Ok((
                name("product", &product, ProductName::new)?,
                conversion(quantity(&from_unit, from)?, quantity(&to_unit, to)?)?,
            ))
        })
        .collect()
    }

    fn set_conversion(
        &self,
        product: &ProductName,
        conversion: Conversion,
    ) -> Result<(), StoreError> {
        let from = conversion.from();
        let to = conversion.to();
        self.in_savepoint(|| {
            self.connection
                .execute(
                    "DELETE FROM conversions WHERE product = ?1 \
                 AND ((from_unit = ?2 AND to_unit = ?3) OR (from_unit = ?3 AND to_unit = ?2))",
                    params![
                        product.as_str(),
                        from.dimension().base_unit(),
                        to.dimension().base_unit()
                    ],
                )
                .map_err(boxed)?;
            self.connection
                .execute(
                    "INSERT INTO conversions \
                 (product, from_unit, from_thousandths, to_unit, to_thousandths) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        product.as_str(),
                        from.dimension().base_unit(),
                        thousandths(from)?,
                        to.dimension().base_unit(),
                        thousandths(to)?
                    ],
                )
                .map_err(boxed)?;
            Ok(())
        })
    }
}
