//! The JSON shapes of requests and responses.

use chrono::NaiveDate;
use rmcp::schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use spantry_domain::conversion::Conversion;
use spantry_domain::inventory::{Consumed, Item, ItemView, ProductName, ShelfLife};
use spantry_domain::kitchen::{
    Cooked, MissingReason, Plan, PlannedCooking, ShoppingEntry, ShoppingList,
};
use spantry_domain::receipt::{Line, Receipt};
use spantry_domain::recipe::{Recipe, RecipeName};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AddItem {
    pub product: String,
    pub quantity: String,
    pub category: Option<String>,
    pub location: Option<String>,
    pub best_before: Option<NaiveDate>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoveItem {
    pub location: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EatItem {
    /// How much was eaten; all of it when absent.
    pub quantity: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EatProduct {
    /// How much was eaten; one portion when absent.
    pub quantity: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TakeOut {
    /// Where it was taken from; anywhere when absent.
    pub from: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetShelfLife {
    pub category: String,
    pub location: String,
    pub opened: bool,
    pub days: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetConversion {
    pub product: String,
    pub from: String,
    pub to: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AddRecipe {
    pub name: String,
    pub portions: u32,
    pub tags: Vec<String>,
    /// Each as the CLI takes it, such as "500 g köttfärs".
    pub ingredients: Vec<String>,
    /// Each as the CLI takes it, such as "½ dl baconfett (condiments)".
    #[serde(default)]
    pub byproducts: Vec<String>,
}

#[derive(Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
#[serde(deny_unknown_fields)]
pub struct RecipeFilter {
    /// batch, solo or party; every recipe when absent.
    pub tag: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cook {
    pub recipe: String,
    pub batches: Option<u32>,
    pub freeze: Option<u32>,
}

#[derive(Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
#[serde(deny_unknown_fields)]
pub struct NewPlan {
    /// How many portions are needed in total.
    pub portions: u32,
    /// How many days they cover; a week when absent.
    pub days: Option<u32>,
    /// The first day, as YYYY-MM-DD; today when absent.
    #[schemars(with = "Option<String>")]
    pub start: Option<NaiveDate>,
}

#[derive(Serialize)]
pub struct Health {
    pub status: &'static str,
    pub version: &'static str,
}

#[derive(Serialize)]
pub struct ItemJson {
    pub id: i64,
    pub product: String,
    pub category: String,
    pub quantity: String,
    pub location: String,
    pub opened_on: Option<NaiveDate>,
    pub stored_on: NaiveDate,
    pub best_before: Option<NaiveDate>,
    pub expires_on: NaiveDate,
    pub days_left: i64,
}

impl From<&ItemView> for ItemJson {
    fn from(view: &ItemView) -> Self {
        let item = &view.item;
        ItemJson {
            id: item.id.0,
            product: item.product.to_string(),
            category: item.category.to_string(),
            quantity: item.quantity.to_string(),
            location: item.facts.location.to_string(),
            opened_on: item.facts.opened_on,
            stored_on: item.facts.stored_on,
            best_before: item.facts.printed_best_before,
            expires_on: view.expires_on,
            days_left: view.days_left,
        }
    }
}

#[derive(Serialize)]
pub struct RemovedItem {
    pub id: i64,
    pub product: String,
    pub quantity: String,
}

impl From<&Item> for RemovedItem {
    fn from(item: &Item) -> Self {
        RemovedItem {
            id: item.id.0,
            product: item.product.to_string(),
            quantity: item.quantity.to_string(),
        }
    }
}

/// What is left after eating: the item, or nothing when it was finished.
#[derive(Serialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum Eaten {
    Remaining { item: ItemJson },
    Finished { item: RemovedItem },
}

impl From<&Consumed> for Eaten {
    fn from(consumed: &Consumed) -> Self {
        match consumed {
            Consumed::Remaining(view) => Eaten::Remaining { item: view.into() },
            Consumed::Finished(item) => Eaten::Finished { item: item.into() },
        }
    }
}

#[derive(Serialize)]
pub struct ShelfLifeJson {
    pub category: String,
    pub location: String,
    pub opened: bool,
    pub days: u32,
}

impl From<&ShelfLife> for ShelfLifeJson {
    fn from(row: &ShelfLife) -> Self {
        ShelfLifeJson {
            category: row.category.to_string(),
            location: row.location.to_string(),
            opened: row.opened,
            days: row.days,
        }
    }
}

#[derive(Serialize)]
pub struct ConversionJson {
    pub product: String,
    pub from: String,
    pub to: String,
}

impl From<&(ProductName, Conversion)> for ConversionJson {
    fn from((product, conversion): &(ProductName, Conversion)) -> Self {
        ConversionJson {
            product: product.to_string(),
            from: conversion.from().to_string(),
            to: conversion.to().to_string(),
        }
    }
}

#[derive(Serialize)]
pub struct IngredientJson {
    pub product: String,
    pub quantity: String,
}

#[derive(Serialize)]
pub struct ByproductJson {
    pub product: String,
    pub quantity: String,
    pub category: String,
}

#[derive(Serialize)]
pub struct RecipeJson {
    pub name: String,
    pub portions: u32,
    pub tags: Vec<&'static str>,
    pub ingredients: Vec<IngredientJson>,
    pub byproducts: Vec<ByproductJson>,
}

impl From<&Recipe> for RecipeJson {
    fn from(recipe: &Recipe) -> Self {
        RecipeJson {
            name: recipe.name().to_string(),
            portions: recipe.portions(),
            tags: recipe.tags().iter().map(|tag| tag.name()).collect(),
            ingredients: recipe
                .ingredients()
                .iter()
                .map(|ingredient| IngredientJson {
                    product: ingredient.product.to_string(),
                    quantity: ingredient.quantity.to_string(),
                })
                .collect(),
            byproducts: recipe
                .byproducts()
                .iter()
                .map(|byproduct| ByproductJson {
                    product: byproduct.product.to_string(),
                    quantity: byproduct.quantity.to_string(),
                    category: byproduct.category.to_string(),
                })
                .collect(),
        }
    }
}

#[derive(Serialize)]
pub struct RotationDish {
    pub name: String,
    pub last_cooked: Option<NaiveDate>,
}

impl From<&(RecipeName, Option<NaiveDate>)> for RotationDish {
    fn from((name, last_cooked): &(RecipeName, Option<NaiveDate>)) -> Self {
        RotationDish {
            name: name.to_string(),
            last_cooked: *last_cooked,
        }
    }
}

#[derive(Serialize)]
pub struct MissingJson {
    pub product: String,
    pub quantity: String,
    pub reason: &'static str,
}

#[derive(Serialize)]
pub struct StoredByproductJson {
    pub item: ItemJson,
    /// The recipes that have it as an ingredient.
    pub used_in: Vec<String>,
}

#[derive(Serialize)]
pub struct CookedJson {
    pub recipe: String,
    pub cooked_on: NaiveDate,
    pub batches: u32,
    pub portions: u32,
    pub stored: Vec<ItemJson>,
    pub byproducts: Vec<StoredByproductJson>,
    /// Ingredients that could not be taken from stock.
    pub missing: Vec<MissingJson>,
}

impl From<&Cooked> for CookedJson {
    fn from(cooked: &Cooked) -> Self {
        CookedJson {
            recipe: cooked.session.recipe.to_string(),
            cooked_on: cooked.session.cooked_on,
            batches: cooked.session.batches,
            portions: cooked.session.portions,
            stored: cooked.stored.iter().map(ItemJson::from).collect(),
            byproducts: cooked
                .byproducts
                .iter()
                .map(|byproduct| StoredByproductJson {
                    item: (&byproduct.view).into(),
                    used_in: byproduct.used_in.iter().map(ToString::to_string).collect(),
                })
                .collect(),
            missing: cooked
                .missing
                .iter()
                .map(|missing| MissingJson {
                    product: missing.product.to_string(),
                    quantity: missing.quantity.to_string(),
                    reason: match missing.reason {
                        MissingReason::NotInStock => "not_in_stock",
                        MissingReason::NoConversion => "no_conversion",
                    },
                })
                .collect(),
        }
    }
}

#[derive(Serialize)]
pub struct PlannedJson {
    pub recipe: String,
    pub cook_on: NaiveDate,
    pub batches: u32,
    pub portions: u32,
    pub freeze: u32,
    pub batches_cooked: u32,
    pub done: bool,
}

impl From<&PlannedCooking> for PlannedJson {
    fn from(planned: &PlannedCooking) -> Self {
        PlannedJson {
            recipe: planned.recipe.to_string(),
            cook_on: planned.cook_on,
            batches: planned.batches,
            portions: planned.portions,
            freeze: planned.freeze,
            batches_cooked: planned.batches_cooked,
            done: planned.is_done(),
        }
    }
}

#[derive(Serialize)]
pub struct PlanJson {
    pub start: NaiveDate,
    pub days: u32,
    pub portions: u32,
    pub from_stock: u32,
    pub cooking: Vec<PlannedJson>,
}

impl From<&Plan> for PlanJson {
    fn from(plan: &Plan) -> Self {
        PlanJson {
            start: plan.demand.start,
            days: plan.demand.days,
            portions: plan.demand.portions,
            from_stock: plan.from_stock,
            cooking: plan.cooking.iter().map(PlannedJson::from).collect(),
        }
    }
}

#[derive(Serialize)]
pub struct ShoppingEntryJson {
    pub product: String,
    pub quantity: String,
    pub category: Option<String>,
    pub held_in_another_unit: bool,
}

impl From<&ShoppingEntry> for ShoppingEntryJson {
    fn from(entry: &ShoppingEntry) -> Self {
        ShoppingEntryJson {
            product: entry.product.to_string(),
            quantity: entry.quantity.to_string(),
            category: entry.category.as_ref().map(ToString::to_string),
            held_in_another_unit: entry.held_in_another_unit,
        }
    }
}

#[derive(Serialize)]
pub struct ShoppingListJson {
    pub entries: Vec<ShoppingEntryJson>,
}

impl From<&ShoppingList> for ShoppingListJson {
    fn from(list: &ShoppingList) -> Self {
        ShoppingListJson {
            entries: list.entries.iter().map(ShoppingEntryJson::from).collect(),
        }
    }
}

/// What a waiting line is; what is absent is taken from its suggestion.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AcceptLine {
    pub product: Option<String>,
    pub category: Option<String>,
    pub quantity: Option<String>,
    pub location: Option<String>,
}

#[derive(Serialize)]
pub struct ReceiptJson {
    pub id: i64,
    pub shop: Option<String>,
    pub bought_at: Option<String>,
    pub total: String,
    /// Whether the lines sum to the total. When they do not, something was
    /// misread and all food waits.
    pub adds_up: bool,
    pub lines: Vec<LineJson>,
}

impl From<&Receipt> for ReceiptJson {
    fn from(receipt: &Receipt) -> Self {
        ReceiptJson {
            id: receipt.id.0,
            shop: receipt.shop.clone(),
            bought_at: receipt
                .bought_at
                .map(|at| at.format("%Y-%m-%dT%H:%M").to_string()),
            total: receipt.total.to_string(),
            adds_up: receipt.adds_up,
            lines: receipt.lines.iter().map(LineJson::from).collect(),
        }
    }
}

#[derive(Serialize)]
pub struct LineJson {
    pub id: i64,
    pub receipt: i64,
    pub printed: String,
    pub price: String,
    pub state: &'static str,
    pub product: Option<String>,
    pub category: Option<String>,
    pub quantity: Option<String>,
    pub location: Option<String>,
}

impl From<&Line> for LineJson {
    fn from(line: &Line) -> Self {
        let entry = &line.entry;
        LineJson {
            id: line.id.0,
            receipt: line.receipt.0,
            printed: entry.printed.to_string(),
            price: entry.price.to_string(),
            state: entry.state.name(),
            product: entry.product.as_ref().map(ToString::to_string),
            category: entry.category.as_ref().map(ToString::to_string),
            quantity: entry.quantity.map(|quantity| quantity.to_string()),
            location: entry.location.map(|place| place.to_string()),
        }
    }
}
