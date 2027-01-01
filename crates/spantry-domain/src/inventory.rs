//! The food in the home: what there is, how much, where, and when it expires.

use std::cmp::Ordering;
use std::fmt;

use chrono::NaiveDate;

use crate::conversion::{Conversion, ConversionError, convert};
use crate::expiry::{ExpiryError, Location, ShelfLifeDays, StorageFacts, expires_on};
use crate::quantity::{Dimension, Quantity, QuantityError};

/// The current date, as the household sees it.
pub trait Clock {
    fn today(&self) -> NaiveDate;
}

impl<C: Clock + ?Sized> Clock for &C {
    fn today(&self) -> NaiveDate {
        (**self).today()
    }
}

/// A product name, trimmed and lower-cased so "Mjölk" and "mjölk " match.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProductName(pub(crate) String);

/// A category name, trimmed and lower-cased. Categories are the rows of the shelf-life table.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Category(pub(crate) String);

/// A name that is empty after trimming.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a name cannot be empty")]
pub struct EmptyName;

pub(crate) fn normalise(text: &str) -> Result<String, EmptyName> {
    let name = text.trim().to_lowercase();
    if name.is_empty() {
        Err(EmptyName)
    } else {
        Ok(name)
    }
}

impl ProductName {
    /// # Errors
    /// [`EmptyName`] when `text` is blank.
    pub fn new(text: &str) -> Result<Self, EmptyName> {
        normalise(text).map(ProductName)
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Category {
    /// # Errors
    /// [`EmptyName`] when `text` is blank.
    pub fn new(text: &str) -> Result<Self, EmptyName> {
        normalise(text).map(Category)
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ProductName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Display for Category {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Identifies a stored item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ItemId(pub i64);

impl fmt::Display for ItemId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// An item as it is about to be stored, before it has an id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewItem {
    pub product: ProductName,
    pub category: Category,
    pub quantity: Quantity,
    pub facts: StorageFacts,
}

/// One stored lot of a product: a pack of milk, a bag of frozen peas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub id: ItemId,
    pub product: ProductName,
    pub category: Category,
    pub quantity: Quantity,
    pub facts: StorageFacts,
}

/// An item together with its derived expiry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemView {
    pub item: Item,
    pub expires_on: NaiveDate,
    /// Days from today until `expires_on`; negative once expired.
    pub days_left: i64,
}

/// How many days a category keeps in one location and opened state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShelfLife {
    pub category: Category,
    pub location: Location,
    pub opened: bool,
    pub days: u32,
}

/// A failure inside a [`Store`] implementation.
#[derive(Debug, thiserror::Error)]
#[error("storage failed: {0}")]
pub struct StoreError(#[from] pub Box<dyn std::error::Error + Send + Sync>);

/// Where products, items and the shelf-life table are kept.
pub trait Store {
    /// Runs `work` so that either all of the store writes it makes land or
    /// none do.
    ///
    /// # Errors
    /// The error `work` returns, after its writes are undone, or a
    /// [`StoreError`] when the store cannot start, keep or undo them.
    fn atomically<T, E: From<StoreError>>(
        &self,
        work: impl FnOnce() -> Result<T, E>,
    ) -> Result<T, E>;

    /// The category a product was first stored under, if it has been stored before.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be read.
    fn product_category(&self, product: &ProductName) -> Result<Option<Category>, StoreError>;

    /// Every product that has been stored, with its category, ordered by name.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be read.
    fn products(&self) -> Result<Vec<(ProductName, Category)>, StoreError>;

    /// Records that `product` belongs to `category`.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be written.
    fn save_product(&self, product: &ProductName, category: &Category) -> Result<(), StoreError>;

    /// The shelf-life table, ordered by category, location and opened state.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be read.
    fn shelf_lives(&self) -> Result<Vec<ShelfLife>, StoreError>;

    /// Adds or replaces one row of the shelf-life table.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be written.
    fn set_shelf_life(&self, shelf_life: &ShelfLife) -> Result<(), StoreError>;

    /// Stores a new item and returns its id.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be written.
    fn insert_item(&self, item: &NewItem) -> Result<ItemId, StoreError>;

    /// # Errors
    /// [`StoreError`] when the store cannot be read.
    fn item(&self, id: ItemId) -> Result<Option<Item>, StoreError>;

    /// # Errors
    /// [`StoreError`] when the store cannot be read.
    fn items(&self) -> Result<Vec<Item>, StoreError>;

    /// Replaces the stored item with the same id.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be written.
    fn update_item(&self, item: &Item) -> Result<(), StoreError>;

    /// Removes an item and says whether there was one to remove.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be written.
    fn remove_item(&self, id: ItemId) -> Result<bool, StoreError>;

    /// The conversions known for one product.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be read.
    fn conversions(&self, product: &ProductName) -> Result<Vec<Conversion>, StoreError>;

    /// Every known conversion, ordered by product.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be read.
    fn all_conversions(&self) -> Result<Vec<(ProductName, Conversion)>, StoreError>;

    /// Stores a conversion for a product, replacing any it already has
    /// between the same two dimensions, in either direction.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be written.
    fn set_conversion(
        &self,
        product: &ProductName,
        conversion: Conversion,
    ) -> Result<(), StoreError>;
}

impl<S: Store + ?Sized> Store for &S {
    fn atomically<T, E: From<StoreError>>(
        &self,
        work: impl FnOnce() -> Result<T, E>,
    ) -> Result<T, E> {
        (**self).atomically(work)
    }
    fn product_category(&self, product: &ProductName) -> Result<Option<Category>, StoreError> {
        (**self).product_category(product)
    }
    fn products(&self) -> Result<Vec<(ProductName, Category)>, StoreError> {
        (**self).products()
    }
    fn save_product(&self, product: &ProductName, category: &Category) -> Result<(), StoreError> {
        (**self).save_product(product, category)
    }
    fn shelf_lives(&self) -> Result<Vec<ShelfLife>, StoreError> {
        (**self).shelf_lives()
    }
    fn set_shelf_life(&self, shelf_life: &ShelfLife) -> Result<(), StoreError> {
        (**self).set_shelf_life(shelf_life)
    }
    fn insert_item(&self, item: &NewItem) -> Result<ItemId, StoreError> {
        (**self).insert_item(item)
    }
    fn item(&self, id: ItemId) -> Result<Option<Item>, StoreError> {
        (**self).item(id)
    }
    fn items(&self) -> Result<Vec<Item>, StoreError> {
        (**self).items()
    }
    fn update_item(&self, item: &Item) -> Result<(), StoreError> {
        (**self).update_item(item)
    }
    fn remove_item(&self, id: ItemId) -> Result<bool, StoreError> {
        (**self).remove_item(id)
    }
    fn conversions(&self, product: &ProductName) -> Result<Vec<Conversion>, StoreError> {
        (**self).conversions(product)
    }
    fn all_conversions(&self) -> Result<Vec<(ProductName, Conversion)>, StoreError> {
        (**self).all_conversions()
    }
    fn set_conversion(
        &self,
        product: &ProductName,
        conversion: Conversion,
    ) -> Result<(), StoreError> {
        (**self).set_conversion(product, conversion)
    }
}

/// Why part of an amount could not be taken from stock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MissingReason {
    /// There was not enough of the product in stock.
    NotInStock,
    /// The product is stored in a unit the amount cannot be converted to.
    NoConversion,
}

/// One portion: what eating a product means when no amount is given.
pub const PORTION: Quantity = Quantity::from_thousandths(Dimension::Count, 1000);

/// Why an inventory operation was refused.
#[derive(Debug, thiserror::Error)]
pub enum InventoryError {
    #[error("{0} has not been stored before; give its category")]
    CategoryNeeded(ProductName),
    #[error("{product} is already stored as {stored}, not {given}")]
    CategoryConflict {
        product: ProductName,
        stored: Category,
        given: Category,
    },
    #[error("unknown category {category}; known categories are: {known}")]
    UnknownCategory { category: Category, known: String },
    #[error(
        "no shelf life for {category} in the {location} when {}",
        if *.opened { "opened" } else { "unopened" }
    )]
    MissingShelfLife {
        category: Category,
        location: Location,
        opened: bool,
    },
    #[error(
        "the shelf life of {category} in the {location} reaches past the last representable date"
    )]
    ExpiryOutOfRange {
        category: Category,
        location: Location,
    },
    #[error("taking nothing from item {0} changes nothing")]
    NothingTaken(ItemId),
    #[error(
        "not enough {product} is stored: {short} short{}",
        if *.reason == MissingReason::NoConversion { " (some is stored in a unit with no conversion)" } else { "" }
    )]
    NotEnoughStored {
        product: ProductName,
        short: Quantity,
        reason: MissingReason,
    },
    #[error("a portion of {0} has no size; add a conversion from 1 st, or give the amount")]
    NoPortionSize(ProductName),
    #[error(
        "no {product} is stored{}",
        .location.map_or(String::new(), |location| format!(" in the {location}"))
    )]
    NoneStored {
        product: ProductName,
        location: Option<Location>,
    },
    #[error("no item with id {0}")]
    ItemNotFound(ItemId),
    #[error("item {0} is already opened")]
    AlreadyOpened(ItemId),
    #[error("item {0} is already in the {1}")]
    AlreadyThere(ItemId, Location),
    #[error("{product}: {source}")]
    Conversion {
        product: ProductName,
        source: ConversionError,
    },
    #[error(transparent)]
    Quantity(#[from] QuantityError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// What is left after eating or using an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Consumed {
    /// Some is left; the item is now opened.
    Remaining(ItemView),
    /// Nothing is left and the item is gone.
    Finished(Item),
}

/// A request to store a new item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddItem {
    pub product: ProductName,
    /// Needed the first time a product is stored; afterwards it may be left out.
    pub category: Option<Category>,
    pub quantity: Quantity,
    pub location: Location,
    pub printed_best_before: Option<NaiveDate>,
}

/// The inventory operations every surface drives.
pub struct Inventory<S, C> {
    store: S,
    clock: C,
}

impl<S: Store, C: Clock> Inventory<S, C> {
    pub fn new(store: S, clock: C) -> Self {
        Inventory { store, clock }
    }

    /// Stores a new item and returns it with its expiry.
    ///
    /// # Errors
    /// [`InventoryError::CategoryNeeded`] for a new product without a category,
    /// [`InventoryError::UnknownCategory`] for a category missing from the
    /// shelf-life table, and [`InventoryError::MissingShelfLife`] when the
    /// table has no row the expiry rule needs.
    pub fn add(&self, request: AddItem) -> Result<ItemView, InventoryError> {
        let shelf_lives = self.store.shelf_lives()?;
        let known_category = self.store.product_category(&request.product)?;
        let category = match (request.category, known_category) {
            (Some(given), Some(stored)) if given != stored => {
                return Err(InventoryError::CategoryConflict {
                    product: request.product,
                    stored,
                    given,
                });
            }
            (Some(category), _) | (None, Some(category)) => category,
            (None, None) => return Err(InventoryError::CategoryNeeded(request.product)),
        };
        if !shelf_lives.iter().any(|row| row.category == category) {
            return Err(unknown_category(category, &shelf_lives));
        }
        let new_item = NewItem {
            product: request.product,
            category,
            quantity: request.quantity,
            facts: StorageFacts {
                location: request.location,
                printed_best_before: request.printed_best_before,
                opened_on: None,
                stored_on: self.clock.today(),
            },
        };
        let (expires, days_left) =
            self.expiry(&new_item.category, &new_item.facts, &shelf_lives)?;

        self.store
            .save_product(&new_item.product, &new_item.category)?;
        let id = self.store.insert_item(&new_item)?;
        let item = Item {
            id,
            product: new_item.product,
            category: new_item.category,
            quantity: new_item.quantity,
            facts: new_item.facts,
        };
        Ok(ItemView {
            item,
            expires_on: expires,
            days_left,
        })
    }

    /// Every stored item, soonest expiry first.
    ///
    /// # Errors
    /// [`InventoryError::MissingShelfLife`] if a stored item no longer has the
    /// shelf-life row its expiry needs, or a store failure.
    pub fn list(&self) -> Result<Vec<ItemView>, InventoryError> {
        let shelf_lives = self.store.shelf_lives()?;
        let mut views = self
            .store
            .items()?
            .into_iter()
            .map(|item| self.view(item, &shelf_lives))
            .collect::<Result<Vec<_>, _>>()?;
        views.sort_by_key(|view| (view.expires_on, view.item.id));
        Ok(views)
    }

    /// Marks an item as opened today.
    ///
    /// # Errors
    /// [`InventoryError::AlreadyOpened`], [`InventoryError::ItemNotFound`], or a
    /// missing shelf life for the opened state.
    pub fn open(&self, id: ItemId) -> Result<ItemView, InventoryError> {
        let mut item = self.find(id)?;
        if item.facts.is_opened() {
            return Err(InventoryError::AlreadyOpened(id));
        }
        item.facts.opened_on = Some(self.clock.today());
        self.save(item)
    }

    /// Moves an item to another location, counting its storage from today.
    ///
    /// # Errors
    /// [`InventoryError::AlreadyThere`], [`InventoryError::ItemNotFound`], or a
    /// missing shelf life in the new location.
    pub fn move_to(&self, id: ItemId, location: Location) -> Result<ItemView, InventoryError> {
        let mut item = self.find(id)?;
        if item.facts.location == location {
            return Err(InventoryError::AlreadyThere(id, location));
        }
        item.facts.location = location;
        item.facts.stored_on = self.clock.today();
        self.save(item)
    }

    /// Takes `quantity` of an item, or all of it when `quantity` is `None`.
    /// A quantity in another dimension is converted with the product's
    /// conversions. Taking part of an unopened item opens it.
    ///
    /// # Errors
    /// [`InventoryError::Conversion`] when no conversion links the
    /// dimensions, [`InventoryError::Quantity`] when `quantity` is more than
    /// is left, [`InventoryError::ItemNotFound`], or a missing shelf life for
    /// the opened state.
    pub fn consume(
        &self,
        id: ItemId,
        quantity: Option<Quantity>,
    ) -> Result<Consumed, InventoryError> {
        let mut item = self.find(id)?;
        let remaining = match quantity {
            Some(taken) if taken.is_zero() => return Err(InventoryError::NothingTaken(id)),
            Some(taken) => self.remaining_after(&item, taken)?,
            None => Quantity::from_thousandths(item.quantity.dimension(), 0),
        };
        if remaining.is_zero() {
            self.remove(id)?;
            return Ok(Consumed::Finished(item));
        }
        item.quantity = remaining;
        if !item.facts.is_opened() {
            item.facts.opened_on = Some(self.clock.today());
        }
        self.save(item).map(Consumed::Remaining)
    }

    /// Eats or uses `quantity` of a product, one [`PORTION`] when `None`,
    /// from its items soonest expiry first and through its conversions.
    /// Returns what is left of the product, soonest expiry first.
    ///
    /// # Errors
    /// [`InventoryError::NoneStored`] when none of the product is stored,
    /// [`InventoryError::NotEnoughStored`], with nothing changed, when the
    /// stock does not hold that much, [`InventoryError::NoPortionSize`]
    /// when no amount is given and the product is not kept in portions; a missing shelf life for an item that
    /// gets opened; or a store failure.
    pub fn eat_product(
        &self,
        product: &ProductName,
        quantity: Option<Quantity>,
    ) -> Result<Vec<ItemView>, InventoryError> {
        self.store.atomically(|| {
            if !self
                .list()?
                .iter()
                .any(|view| &view.item.product == product)
            {
                return Err(InventoryError::NoneStored {
                    product: product.clone(),
                    location: None,
                });
            }
            if let Some((short, reason)) = self.take(product, quantity.unwrap_or(PORTION))? {
                if quantity.is_none() && reason == MissingReason::NoConversion {
                    return Err(InventoryError::NoPortionSize(product.clone()));
                }
                return Err(InventoryError::NotEnoughStored {
                    product: product.clone(),
                    short,
                    reason,
                });
            }
            Ok(self
                .list()?
                .into_iter()
                .filter(|view| &view.item.product == product)
                .collect())
        })
    }

    /// Removes the soonest-expiring whole item of a product, from
    /// `location` when one is given, and returns it.
    ///
    /// # Errors
    /// [`InventoryError::NoneStored`] when there is no such item, or a store
    /// failure.
    pub fn take_out(
        &self,
        product: &ProductName,
        location: Option<Location>,
    ) -> Result<Item, InventoryError> {
        self.store.atomically(|| {
            let view = self
                .list()?
                .into_iter()
                .find(|view| {
                    &view.item.product == product
                        && location.is_none_or(|location| view.item.facts.location == location)
                })
                .ok_or_else(|| InventoryError::NoneStored {
                    product: product.clone(),
                    location,
                })?;
            self.remove(view.item.id)?;
            Ok(view.item)
        })
    }

    /// Takes `needed` of `product` from its items, soonest expiry first and
    /// through its conversions, and returns what could not be taken and why.
    /// Callers that must take all or nothing run it inside
    /// [`Store::atomically`].
    ///
    /// # Errors
    /// A conversion that overflows, a missing shelf life for an item that
    /// gets opened, or a store failure.
    pub fn take(
        &self,
        product: &ProductName,
        needed: Quantity,
    ) -> Result<Option<(Quantity, MissingReason)>, InventoryError> {
        let conversions = self.store.conversions(product)?;
        let conversion_error = |source| InventoryError::Conversion {
            product: product.clone(),
            source,
        };
        let mut remaining = needed;
        let mut unconvertible = false;
        for view in self.list()? {
            if remaining.is_zero() {
                break;
            }
            if &view.item.product != product {
                continue;
            }
            let held = view.item.quantity;
            let wanted = match convert(remaining, held.dimension(), &conversions) {
                Ok(wanted) => wanted,
                Err(ConversionError::Missing { .. }) => {
                    unconvertible = true;
                    continue;
                }
                Err(other) => return Err(conversion_error(other)),
            };
            if wanted.is_zero() {
                // Less than a thousandth of the unit the stock is kept in:
                // too little to take from it, and too little to be missing.
                remaining = wanted;
                break;
            }
            let taken = if wanted.thousandths() <= held.thousandths() {
                wanted
            } else {
                held
            };
            self.consume(view.item.id, Some(taken))?;
            let left = wanted.checked_sub(taken)?;
            remaining =
                convert(left, needed.dimension(), &conversions).map_err(conversion_error)?;
        }
        Ok((!remaining.is_zero()).then_some((
            remaining,
            if unconvertible {
                MissingReason::NoConversion
            } else {
                MissingReason::NotInStock
            },
        )))
    }

    /// What is left of `item` after taking `taken`, comparing in the unit
    /// `taken` is given in, so that rounding through a conversion can neither
    /// leave a residue nor refuse the last of an item.
    fn remaining_after(&self, item: &Item, taken: Quantity) -> Result<Quantity, InventoryError> {
        let conversions = self.store.conversions(&item.product)?;
        let convert_to = |quantity: Quantity, dimension| {
            convert(quantity, dimension, &conversions).map_err(|source| {
                InventoryError::Conversion {
                    product: item.product.clone(),
                    source,
                }
            })
        };
        let held = convert_to(item.quantity, taken.dimension())?;
        let none_left = Quantity::from_thousandths(item.quantity.dimension(), 0);
        match taken.thousandths().cmp(&held.thousandths()) {
            Ordering::Greater => Err(QuantityError::NotEnough {
                available: held,
                wanted: taken,
            }
            .into()),
            Ordering::Equal => Ok(none_left),
            Ordering::Less => {
                let in_item_unit = convert_to(taken, item.quantity.dimension())?;
                if in_item_unit.is_zero() {
                    return Err(InventoryError::NothingTaken(item.id));
                }
                let left = item.quantity.checked_sub(in_item_unit)?;
                if convert_to(left, taken.dimension())?.is_zero() {
                    Ok(none_left)
                } else {
                    Ok(left)
                }
            }
        }
    }

    /// Every known conversion between mass, volume and count, by product.
    ///
    /// # Errors
    /// A store failure.
    pub fn conversions(&self) -> Result<Vec<(ProductName, Conversion)>, InventoryError> {
        Ok(self.store.all_conversions()?)
    }

    /// Records how a product's amounts convert between two dimensions.
    ///
    /// # Errors
    /// A store failure.
    pub fn set_conversion(
        &self,
        product: &ProductName,
        conversion: Conversion,
    ) -> Result<(), InventoryError> {
        Ok(self.store.set_conversion(product, conversion)?)
    }

    /// Throws an item away.
    ///
    /// # Errors
    /// [`InventoryError::ItemNotFound`] or a store failure.
    pub fn discard(&self, id: ItemId) -> Result<Item, InventoryError> {
        let item = self.find(id)?;
        self.remove(id)?;
        Ok(item)
    }

    /// Removes an item, refusing when it is already gone, such as when
    /// another process removed it between our read and this write.
    fn remove(&self, id: ItemId) -> Result<(), InventoryError> {
        if self.store.remove_item(id)? {
            Ok(())
        } else {
            Err(InventoryError::ItemNotFound(id))
        }
    }

    /// The shelf-life table.
    ///
    /// # Errors
    /// A store failure.
    pub fn shelf_lives(&self) -> Result<Vec<ShelfLife>, InventoryError> {
        Ok(self.store.shelf_lives()?)
    }

    /// Adds or replaces a row of the shelf-life table. A new category comes
    /// into being with its first row.
    ///
    /// # Errors
    /// A store failure.
    pub fn set_shelf_life(&self, shelf_life: &ShelfLife) -> Result<(), InventoryError> {
        Ok(self.store.set_shelf_life(shelf_life)?)
    }

    fn find(&self, id: ItemId) -> Result<Item, InventoryError> {
        self.store.item(id)?.ok_or(InventoryError::ItemNotFound(id))
    }

    /// Checks the changed item still has an expiry, then stores it.
    fn save(&self, item: Item) -> Result<ItemView, InventoryError> {
        let view = self.view(item, &self.store.shelf_lives()?)?;
        self.store.update_item(&view.item)?;
        Ok(view)
    }

    fn view(&self, item: Item, shelf_lives: &[ShelfLife]) -> Result<ItemView, InventoryError> {
        let (expires, days_left) = self.expiry(&item.category, &item.facts, shelf_lives)?;
        Ok(ItemView {
            item,
            expires_on: expires,
            days_left,
        })
    }

    fn expiry(
        &self,
        category: &Category,
        facts: &StorageFacts,
        shelf_lives: &[ShelfLife],
    ) -> Result<(NaiveDate, i64), InventoryError> {
        let days = |opened: bool| {
            shelf_lives
                .iter()
                .find(|row| {
                    &row.category == category
                        && row.location == facts.location
                        && row.opened == opened
                })
                .map(|row| row.days)
        };
        let shelf_life = ShelfLifeDays {
            unopened: days(false),
            opened: days(true),
        };
        let expires = expires_on(facts, shelf_life).map_err(|error| match error {
            ExpiryError::MissingShelfLife { opened } => InventoryError::MissingShelfLife {
                category: category.clone(),
                location: facts.location,
                opened,
            },
            ExpiryError::OutOfRange => InventoryError::ExpiryOutOfRange {
                category: category.clone(),
                location: facts.location,
            },
        })?;
        Ok((expires, (expires - self.clock.today()).num_days()))
    }
}

/// Checks that an unopened item of `category` can be stored in `location`.
///
/// # Errors
/// [`InventoryError::UnknownCategory`] or [`InventoryError::MissingShelfLife`].
pub(crate) fn check_keeps(
    category: &Category,
    location: Location,
    shelf_lives: &[ShelfLife],
) -> Result<(), InventoryError> {
    let mut of_category = shelf_lives
        .iter()
        .filter(|row| &row.category == category)
        .peekable();
    if of_category.peek().is_none() {
        return Err(unknown_category(category.clone(), shelf_lives));
    }
    if of_category.any(|row| row.location == location && !row.opened) {
        Ok(())
    } else {
        Err(InventoryError::MissingShelfLife {
            category: category.clone(),
            location,
            opened: false,
        })
    }
}

fn unknown_category(category: Category, shelf_lives: &[ShelfLife]) -> InventoryError {
    let mut known: Vec<&str> = shelf_lives
        .iter()
        .map(|row| row.category.as_str())
        .collect();
    known.dedup();
    InventoryError::UnknownCategory {
        category,
        known: known.join(", "),
    }
}
