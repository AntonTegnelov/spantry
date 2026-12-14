//! Cooking and meal planning: turning recipes and stock into portions, and
//! deciding which batch dishes to cook for the coming days.

use std::collections::HashMap;

use chrono::{Days, NaiveDate};

use crate::conversion::{Conversion, ConversionError, convert};
use crate::expiry::Location;
use crate::inventory::{
    AddItem, Category, Clock, Inventory, InventoryError, ItemId, ItemView, ProductName, Store,
    StoreError,
};
use crate::quantity::{Dimension, Quantity, QuantityError};
use crate::recipe::{Recipe, RecipeError, RecipeName, RecipeStore};

/// The category cooked portions are stored under.
pub const COOKED: &str = "cooked";

/// A batch that was cooked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub recipe: RecipeName,
    pub cooked_on: NaiveDate,
    pub batches: u32,
    pub portions: u32,
}

/// How many portions are needed over a stretch of days.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Demand {
    pub start: NaiveDate,
    pub days: u32,
    pub portions: u32,
}

/// One dish the plan cooks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedCooking {
    pub recipe: RecipeName,
    pub cook_on: NaiveDate,
    pub batches: u32,
    pub portions: u32,
    /// How many of the portions to freeze, because the fridge cannot keep
    /// them until they are eaten.
    pub freeze: u32,
    /// How many of the batches have been cooked so far.
    pub batches_cooked: u32,
}

impl PlannedCooking {
    #[must_use]
    pub fn is_done(&self) -> bool {
        self.batches_cooked >= self.batches
    }
}

/// How a demand is met: portions already in stock, then dishes to cook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub demand: Demand,
    pub from_stock: u32,
    pub cooking: Vec<PlannedCooking>,
}

/// Where cooking sessions and the current plan are kept.
pub trait PlanStore {
    /// # Errors
    /// [`StoreError`] when the store cannot be written.
    fn record_session(&self, session: &Session) -> Result<(), StoreError>;

    /// The most recent day a recipe was cooked, if ever.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be read.
    fn last_cooked(&self, recipe: &RecipeName) -> Result<Option<NaiveDate>, StoreError>;

    /// Replaces the current plan.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be written.
    fn save_plan(&self, plan: &Plan) -> Result<(), StoreError>;

    /// # Errors
    /// [`StoreError`] when the store cannot be read.
    fn plan(&self) -> Result<Option<Plan>, StoreError>;
}

impl<T: PlanStore + ?Sized> PlanStore for &T {
    fn record_session(&self, session: &Session) -> Result<(), StoreError> {
        (**self).record_session(session)
    }
    fn last_cooked(&self, recipe: &RecipeName) -> Result<Option<NaiveDate>, StoreError> {
        (**self).last_cooked(recipe)
    }
    fn save_plan(&self, plan: &Plan) -> Result<(), StoreError> {
        (**self).save_plan(plan)
    }
    fn plan(&self) -> Result<Option<Plan>, StoreError> {
        (**self).plan()
    }
}

/// A request to record that a dish was cooked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CookRequest {
    pub recipe: RecipeName,
    pub batches: u32,
    /// How many of the portions go into the freezer; the rest go into the fridge.
    pub freeze: u32,
}

/// Why part of an ingredient could not be taken from stock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MissingReason {
    /// There was not enough of the product in stock.
    NotInStock,
    /// The product is stored in a unit the ingredient cannot be converted to.
    NoConversion,
}

/// The part of an ingredient that was not taken from stock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Missing {
    pub product: ProductName,
    pub quantity: Quantity,
    pub reason: MissingReason,
}

/// What recording a cooking session did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cooked {
    pub session: Session,
    /// Ingredients, or parts of them, that were not in stock to take.
    pub missing: Vec<Missing>,
    /// The new items holding the portions.
    pub stored: Vec<ItemView>,
}

/// Something to buy for the current plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShoppingEntry {
    pub product: ProductName,
    pub quantity: Quantity,
    /// The product's category, if it has ever been stored.
    pub category: Option<Category>,
    /// Some of the product is in stock, but in a unit that cannot be
    /// converted to the recipe's, so it was not counted.
    pub held_in_another_unit: bool,
}

/// What to buy for the dishes of the current plan that are not cooked yet,
/// grouped by category with products of unknown category last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShoppingList {
    pub entries: Vec<ShoppingEntry>,
}

/// How many days a plan covers when nothing else is said.
pub const DEFAULT_PLAN_DAYS: u32 = 7;

/// Why a cooking or planning request was refused.
#[derive(Debug, thiserror::Error)]
pub enum KitchenError {
    #[error("cook at least one batch")]
    NoBatches,
    #[error("cannot freeze {freeze} portions when {cooked} are cooked")]
    FreezingMoreThanCooked { cooked: u32, freeze: u32 },
    #[error("{0} is already stored under another category than {COOKED}")]
    NotACookedProduct(ProductName),
    #[error("plan at least one day")]
    NoDays,
    #[error("there is no plan to shop for; make one with `spantry plan new`")]
    NoPlan,
    #[error("there are no dishes in the rotation to cook; add one with `spantry rotation add`")]
    EmptyRotation,
    #[error("{0} is too large to work with")]
    TooLarge(&'static str),
    #[error(transparent)]
    Recipe(#[from] RecipeError),
    #[error(transparent)]
    Inventory(#[from] InventoryError),
    #[error(transparent)]
    Conversion(#[from] ConversionError),
    #[error(transparent)]
    Quantity(#[from] QuantityError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// The cooking and planning operations every surface drives.
pub struct Kitchen<S, C> {
    store: S,
    clock: C,
}

impl<S: Store + RecipeStore + PlanStore, C: Clock> Kitchen<S, C> {
    pub fn new(store: S, clock: C) -> Self {
        Kitchen { store, clock }
    }

    fn inventory(&self) -> Inventory<&S, &C> {
        Inventory::new(&self.store, &self.clock)
    }

    /// Records that a dish was cooked today: takes its ingredients from
    /// stock, soonest expiry first, stores the portions, and marks the dish
    /// done in the current plan.
    ///
    /// Ingredients that are not in stock do not stop the cooking; they are
    /// reported in [`Cooked::missing`].
    ///
    /// # Errors
    /// [`KitchenError::NoBatches`], [`KitchenError::FreezingMoreThanCooked`],
    /// [`KitchenError::NotACookedProduct`], an unknown recipe, or a store
    /// failure.
    pub fn cook(&self, request: &CookRequest) -> Result<Cooked, KitchenError> {
        let recipe = self
            .store
            .recipe(&request.recipe)?
            .ok_or_else(|| RecipeError::NotFound(request.recipe.clone()))?;
        if request.batches == 0 {
            return Err(KitchenError::NoBatches);
        }
        let portions = recipe
            .portions()
            .checked_mul(request.batches)
            .ok_or(KitchenError::TooLarge("the number of portions"))?;
        if request.freeze > portions {
            return Err(KitchenError::FreezingMoreThanCooked {
                cooked: portions,
                freeze: request.freeze,
            });
        }
        let product = recipe.name().as_product();
        let cooked = cooked_category();
        if self
            .store
            .product_category(&product)?
            .is_some_and(|category| category != cooked)
        {
            return Err(KitchenError::NotACookedProduct(product));
        }

        self.store.atomically(|| {
            let mut missing = Vec::new();
            for ingredient in recipe.ingredients() {
                let needed = ingredient.quantity.scaled(
                    u64::from(request.batches),
                    1,
                    ingredient.quantity.dimension(),
                )?;
                missing.extend(self.take_from_stock(&ingredient.product, needed)?);
            }

            let mut stored = Vec::new();
            for (count, location) in [
                (portions - request.freeze, Location::Fridge),
                (request.freeze, Location::Freezer),
            ] {
                if count > 0 {
                    stored.push(self.inventory().add(AddItem {
                        product: product.clone(),
                        category: Some(cooked.clone()),
                        quantity: Quantity::from_thousandths(
                            Dimension::Count,
                            u64::from(count) * 1000,
                        ),
                        location,
                        printed_best_before: None,
                    })?);
                }
            }

            let session = Session {
                recipe: recipe.name().clone(),
                cooked_on: self.clock.today(),
                batches: request.batches,
                portions,
            };
            self.store.record_session(&session)?;
            if let Some(mut plan) = self.store.plan()?
                && let Some(planned) = plan
                    .cooking
                    .iter_mut()
                    .find(|planned| !planned.is_done() && planned.recipe == session.recipe)
            {
                planned.batches_cooked = planned
                    .batches_cooked
                    .saturating_add(session.batches)
                    .min(planned.batches);
                self.store.save_plan(&plan)?;
            }
            Ok(Cooked {
                session,
                missing,
                stored,
            })
        })
    }

    /// Takes `needed` of `product` from stock, soonest expiry first, and
    /// returns what could not be taken.
    fn take_from_stock(
        &self,
        product: &ProductName,
        needed: Quantity,
    ) -> Result<Option<Missing>, KitchenError> {
        let conversions = self.store.conversions(product)?;
        let mut remaining = needed;
        let mut unconvertible = false;
        for view in self.inventory().list()? {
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
                Err(other) => {
                    return Err(InventoryError::Conversion {
                        product: product.clone(),
                        source: other,
                    }
                    .into());
                }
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
            self.inventory().consume(view.item.id, Some(taken))?;
            let left = wanted.checked_sub(taken)?;
            remaining = convert(left, needed.dimension(), &conversions).map_err(|source| {
                InventoryError::Conversion {
                    product: product.clone(),
                    source,
                }
            })?;
        }
        Ok((!remaining.is_zero()).then(|| Missing {
            product: product.clone(),
            quantity: remaining,
            reason: if unconvertible {
                MissingReason::NoConversion
            } else {
                MissingReason::NotInStock
            },
        }))
    }

    /// The dishes in the rotation with the day each was last cooked, ordered by name.
    ///
    /// # Errors
    /// A store failure.
    pub fn rotation(&self) -> Result<Vec<(RecipeName, Option<NaiveDate>)>, KitchenError> {
        self.store
            .rotation()?
            .into_iter()
            .map(|name| {
                let last = self.store.last_cooked(&name)?;
                Ok((name, last))
            })
            .collect()
    }

    /// Works out how to meet `demand` and saves it as the current plan.
    ///
    /// Portions already in stock count first. The rest is cooked from the
    /// rotation on the first day: dishes that use food expiring within the
    /// demand come first, then the dish cooked longest ago, one batch at a
    /// time in turn until there are enough portions. Portions the fridge
    /// cannot keep until they are eaten are marked for the freezer.
    ///
    /// # Errors
    /// [`KitchenError::NoDays`], [`KitchenError::EmptyRotation`] when
    /// something must be cooked and the rotation is empty, or a missing
    /// shelf life for cooked food in the fridge.
    pub fn plan(&self, demand: Demand) -> Result<Plan, KitchenError> {
        if demand.days == 0 {
            return Err(KitchenError::NoDays);
        }
        let end = demand
            .start
            .checked_add_days(Days::new(u64::from(demand.days)))
            .ok_or(KitchenError::TooLarge("the number of days"))?;
        let stock = self.inventory().list()?;
        let from_stock = cooked_portions_eaten(&stock, demand);
        let to_cook = demand.portions - from_stock;

        let cooking = if to_cook == 0 {
            Vec::new()
        } else {
            let mut candidates = Vec::new();
            for (name, last_cooked) in self.rotation()? {
                let recipe = self
                    .store
                    .recipe(&name)?
                    .ok_or_else(|| RecipeError::NotFound(name.clone()))?;
                let expiring = expiring_ingredients(&recipe, &stock, demand.start, end);
                candidates.push((recipe, last_cooked, expiring));
            }
            if candidates.is_empty() {
                return Err(KitchenError::EmptyRotation);
            }
            candidates.sort_by(|(a, a_cooked, a_expiring), (b, b_cooked, b_expiring)| {
                b_expiring
                    .cmp(a_expiring)
                    .then(a_cooked.cmp(b_cooked))
                    .then(a.name().cmp(b.name()))
            });
            let recipes: Vec<Recipe> = candidates
                .into_iter()
                .map(|(recipe, _, _)| recipe)
                .collect();
            let fresh_days = self.cooked_fridge_days()?;
            schedule(&recipes, demand, to_cook, fresh_days)?
        };

        let plan = Plan {
            demand,
            from_stock,
            cooking,
        };
        self.store.save_plan(&plan)?;
        Ok(plan)
    }

    /// The plan saved by the last call to [`Kitchen::plan`], if any.
    ///
    /// # Errors
    /// A store failure.
    pub fn current_plan(&self) -> Result<Option<Plan>, KitchenError> {
        Ok(self.store.plan()?)
    }

    /// What to buy so that every dish of the current plan that is not
    /// cooked yet can be cooked on its day.
    ///
    /// Each dish, in cooking order, claims stock of its ingredients that is
    /// still good on its cooking day (or today, once that day has passed),
    /// soonest expiry first, converted to the
    /// recipe's unit. What is not covered goes on the list, summed per
    /// product and unit.
    ///
    /// # Errors
    /// [`KitchenError::NoPlan`], a planned recipe that no longer exists, or
    /// a store failure.
    pub fn shopping_list(&self) -> Result<ShoppingList, KitchenError> {
        let mut plan = self.store.plan()?.ok_or(KitchenError::NoPlan)?;
        plan.cooking.retain(|planned| !planned.is_done());
        plan.cooking.sort_by_key(|planned| planned.cook_on);
        let stock = self.inventory().list()?;
        let today = self.clock.today();
        let mut unclaimed: HashMap<ItemId, Quantity> = stock
            .iter()
            .map(|view| (view.item.id, view.item.quantity))
            .collect();
        let mut entries: Vec<ShoppingEntry> = Vec::new();

        for planned in &plan.cooking {
            let recipe = self
                .store
                .recipe(&planned.recipe)?
                .ok_or_else(|| RecipeError::NotFound(planned.recipe.clone()))?;
            for ingredient in recipe.ingredients() {
                let needed = ingredient.quantity.scaled(
                    u64::from(planned.batches - planned.batches_cooked),
                    1,
                    ingredient.quantity.dimension(),
                )?;
                let usable = stock.iter().filter(|view| {
                    view.item.product == ingredient.product
                        && view.expires_on >= planned.cook_on.max(today)
                });
                let conversions = self.store.conversions(&ingredient.product)?;
                let (short, held_in_another_unit) =
                    claim(needed, usable, &conversions, &mut unclaimed)?;
                if short.is_zero() {
                    continue;
                }
                match entries.iter_mut().find(|entry| {
                    entry.product == ingredient.product
                        && entry.quantity.dimension() == short.dimension()
                }) {
                    Some(entry) => {
                        entry.quantity = entry.quantity.checked_add(short)?;
                        entry.held_in_another_unit |= held_in_another_unit;
                    }
                    None => entries.push(ShoppingEntry {
                        product: ingredient.product.clone(),
                        quantity: short,
                        category: self.store.product_category(&ingredient.product)?,
                        held_in_another_unit,
                    }),
                }
            }
        }
        entries.sort_by(|a, b| {
            (a.category.is_none(), &a.category, &a.product).cmp(&(
                b.category.is_none(),
                &b.category,
                &b.product,
            ))
        });
        Ok(ShoppingList { entries })
    }

    fn cooked_fridge_days(&self) -> Result<u32, KitchenError> {
        let cooked = cooked_category();
        self.store
            .shelf_lives()?
            .into_iter()
            .find(|row| row.category == cooked && row.location == Location::Fridge && !row.opened)
            .map(|row| row.days)
            .ok_or_else(|| {
                InventoryError::MissingShelfLife {
                    category: cooked,
                    location: Location::Fridge,
                    opened: false,
                }
                .into()
            })
    }
}

fn cooked_category() -> Category {
    Category(COOKED.to_owned())
}

/// Claims up to `needed` from the `usable` items' unclaimed amounts and
/// returns what is still short, and whether some stock was skipped because
/// it is held in a unit that cannot be converted to `needed`'s.
fn claim<'a>(
    needed: Quantity,
    usable: impl Iterator<Item = &'a ItemView>,
    conversions: &[Conversion],
    unclaimed: &mut HashMap<ItemId, Quantity>,
) -> Result<(Quantity, bool), KitchenError> {
    let mut short = needed;
    let mut held_in_another_unit = false;
    for view in usable {
        if short.is_zero() {
            break;
        }
        let left = unclaimed[&view.item.id];
        if left.is_zero() {
            continue;
        }
        let available = match convert(left, needed.dimension(), conversions) {
            Ok(available) => available,
            Err(ConversionError::Missing { .. }) => {
                held_in_another_unit = true;
                continue;
            }
            Err(other) => return Err(other.into()),
        };
        if available.thousandths() <= short.thousandths() {
            short = short.checked_sub(available)?;
            unclaimed.insert(
                view.item.id,
                Quantity::from_thousandths(left.dimension(), 0),
            );
        } else {
            let taken = convert(short, left.dimension(), conversions)?;
            // Rounding through a conversion can make `taken` a thousandth
            // larger than what is left; the item is used up either way.
            let rest = if taken.thousandths() >= left.thousandths() {
                Quantity::from_thousandths(left.dimension(), 0)
            } else {
                left.checked_sub(taken)?
            };
            unclaimed.insert(view.item.id, rest);
            short = Quantity::from_thousandths(short.dimension(), 0);
        }
    }
    Ok((short, held_in_another_unit))
}

/// How many portions the demand eats on its days up to and including
/// `last_day`, eating at an even rate. Portions expiring on a day can still
/// be eaten that day.
fn eaten_by(demand: Demand, last_day: NaiveDate) -> u64 {
    let days = (last_day - demand.start).num_days() + 1;
    let days = u64::try_from(days.clamp(0, i64::from(demand.days))).unwrap_or(0);
    (u64::from(demand.portions) * days).div_ceil(u64::from(demand.days))
}

/// How many portions of the demand cooked food in stock covers: each lot,
/// soonest expiry first, covers only what is eaten before it expires.
fn cooked_portions_eaten(stock: &[ItemView], demand: Demand) -> u32 {
    let mut covered: u64 = 0;
    for view in stock {
        if view.item.category.as_str() != COOKED
            || view.item.quantity.dimension() != Dimension::Count
        {
            continue;
        }
        let lot = view.item.quantity.thousandths() / 1000;
        let room = eaten_by(demand, view.expires_on).saturating_sub(covered);
        covered += lot.min(room);
    }
    u32::try_from(covered).expect("covered never exceeds the demand, which is a u32")
}

/// How many of a recipe's ingredients are in stock and expire within the
/// demand: still good on `start`, gone by `end`.
fn expiring_ingredients(
    recipe: &Recipe,
    stock: &[ItemView],
    start: NaiveDate,
    end: NaiveDate,
) -> usize {
    recipe
        .ingredients()
        .iter()
        .filter(|ingredient| {
            stock.iter().any(|view| {
                view.item.product == ingredient.product
                    && view.expires_on >= start
                    && view.expires_on < end
            })
        })
        .count()
}

/// Adds one batch at a time to the ranked `recipes` in turn until they make
/// `to_cook` portions, then marks for freezing what will not be eaten while
/// still fresh, taking it from the last dishes first.
///
/// Whole rounds through the recipes are counted by division, so a large
/// demand costs no more than a small one.
fn schedule(
    recipes: &[Recipe],
    demand: Demand,
    to_cook: u32,
    fresh_days: u32,
) -> Result<Vec<PlannedCooking>, KitchenError> {
    let round: u64 = recipes
        .iter()
        .map(|recipe| u64::from(recipe.portions()))
        .sum();
    let to_cook_wide = u64::from(to_cook);
    let full_rounds = to_cook_wide / round;
    let mut produced = full_rounds * round;
    let mut batches: Vec<u64> = vec![full_rounds; recipes.len()];
    for (recipe, count) in recipes.iter().zip(batches.iter_mut()) {
        if produced >= to_cook_wide {
            break;
        }
        *count += 1;
        produced += u64::from(recipe.portions());
    }

    let mut cooking = Vec::new();
    for (recipe, count) in recipes.iter().zip(batches) {
        if count == 0 {
            continue;
        }
        let portions = u64::from(recipe.portions()) * count;
        cooking.push(PlannedCooking {
            recipe: recipe.name().clone(),
            cook_on: demand.start,
            batches: u32::try_from(count)
                .map_err(|_| KitchenError::TooLarge("the number of batches"))?,
            portions: u32::try_from(portions)
                .map_err(|_| KitchenError::TooLarge("the number of portions"))?,
            freeze: 0,
            batches_cooked: 0,
        });
    }
    let produced =
        u32::try_from(produced).map_err(|_| KitchenError::TooLarge("the number of portions"))?;

    let fresh_until = demand
        .start
        .checked_add_days(Days::new(u64::from(fresh_days)))
        .ok_or(KitchenError::TooLarge("the shelf life of cooked food"))?;
    let eaten_fresh = eaten_by(
        Demand {
            portions: to_cook,
            ..demand
        },
        fresh_until,
    );
    let kept_fresh = u32::try_from(eaten_fresh).map_or(produced, |fresh| fresh.min(produced));
    let mut to_freeze = produced - kept_fresh;
    for planned in cooking.iter_mut().rev() {
        let freeze = to_freeze.min(planned.portions);
        planned.freeze = freeze;
        to_freeze -= freeze;
    }
    Ok(cooking)
}
