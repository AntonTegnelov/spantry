use std::cell::Cell;
use std::rc::Rc;

use chrono::NaiveDate;
use spantry_domain::conversion::Conversion;
use spantry_domain::expiry::Location;
use spantry_domain::inventory::{AddItem, Category, Clock, Inventory, ItemId, ProductName};
use spantry_domain::kitchen::{CookRequest, Demand, Kitchen, KitchenError};
use spantry_domain::quantity::Quantity;
use spantry_domain::recipe::{Cookbook, Ingredient, Recipe, RecipeName, Tag};
use spantry_sqlite::SqliteStore;

#[derive(Clone)]
struct TestClock(Rc<Cell<NaiveDate>>);

impl Clock for TestClock {
    fn today(&self) -> NaiveDate {
        self.0.get()
    }
}

fn date(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

fn quantity(text: &str) -> Quantity {
    text.parse().unwrap()
}

struct Home {
    store: SqliteStore,
    clock: TestClock,
}

impl Home {
    fn new() -> Self {
        Home {
            store: SqliteStore::open_in_memory().unwrap(),
            clock: TestClock(Rc::new(Cell::new(date("2026-12-01")))),
        }
    }

    fn kitchen(&self) -> Kitchen<&SqliteStore, TestClock> {
        Kitchen::new(&self.store, self.clock.clone())
    }

    fn stock(&self, product: &str, category: &str, amount: &str) {
        Inventory::new(&self.store, self.clock.clone())
            .add(AddItem {
                product: ProductName::new(product).unwrap(),
                category: Some(Category::new(category).unwrap()),
                quantity: quantity(amount),
                location: Location::Fridge,
                printed_best_before: None,
            })
            .unwrap();
    }

    fn recipe(&self, title: &str, portions: u32, ingredients: &[&str]) {
        let ingredients: Vec<Ingredient> = ingredients
            .iter()
            .map(|text| text.parse().unwrap())
            .collect();
        let name = RecipeName::new(title).unwrap();
        let cookbook = Cookbook::new(&self.store);
        cookbook
            .add(Recipe::new(name.clone(), portions, [Tag::Batch], ingredients).unwrap())
            .unwrap();
        cookbook.add_to_rotation(&name).unwrap();
    }

    fn plan(&self, start: &str, portions: u32) {
        self.kitchen()
            .plan(Demand {
                start: date(start),
                days: 7,
                portions,
            })
            .unwrap();
    }

    /// The list as "amount product" lines in list order.
    fn list(&self) -> Vec<String> {
        self.kitchen()
            .shopping_list()
            .unwrap()
            .entries
            .iter()
            .map(|entry| format!("{} {}", entry.quantity, entry.product))
            .collect()
    }
}

#[test]
fn without_a_plan_there_is_nothing_to_shop_for() {
    let home = Home::new();

    assert!(matches!(
        home.kitchen().shopping_list(),
        Err(KitchenError::NoPlan)
    ));
}

#[test]
fn the_list_holds_what_the_plan_needs_beyond_the_stock() {
    let home = Home::new();
    home.recipe("chili", 6, &["500 g köttfärs", "2 gul lök"]);
    home.stock("köttfärs", "meat", "200 g");
    home.plan("2026-12-01", 6);

    assert_eq!(home.list(), ["300 g köttfärs", "2 st gul lök"]);
}

#[test]
fn stock_that_expires_before_the_cooking_day_does_not_count() {
    let home = Home::new();
    home.recipe("chili", 6, &["500 g köttfärs"]);
    home.stock("köttfärs", "meat", "500 g");
    home.plan("2026-12-06", 6);

    assert_eq!(home.list(), ["500 g köttfärs"]);
}

#[test]
fn stock_shared_by_two_dishes_is_counted_once() {
    let home = Home::new();
    home.recipe("chili", 6, &["500 g köttfärs"]);
    home.recipe("lasagne", 6, &["500 g köttfärs"]);
    home.stock("köttfärs", "meat", "600 g");
    home.plan("2026-12-01", 12);

    assert_eq!(home.list(), ["400 g köttfärs"]);
}

#[test]
fn stock_in_another_unit_counts_through_the_conversion() {
    let home = Home::new();
    home.recipe("pannkakor", 4, &["180 g ägg"]);
    home.stock("ägg", "eggs", "2 st");
    let egg = Conversion::new(quantity("1 st"), quantity("60 g")).unwrap();
    Inventory::new(&home.store, home.clock.clone())
        .set_conversion(&ProductName::new("ägg").unwrap(), egg)
        .unwrap();
    home.plan("2026-12-01", 4);

    assert_eq!(home.list(), ["60 g ägg"]);
}

#[test]
fn stock_in_a_unit_without_a_conversion_is_flagged_not_counted() {
    let home = Home::new();
    home.recipe("pannkakor", 4, &["180 g ägg"]);
    home.stock("ägg", "eggs", "2 st");
    home.plan("2026-12-01", 4);

    let list = home.kitchen().shopping_list().unwrap();

    assert_eq!(list.entries[0].quantity, quantity("180 g"));
    assert!(list.entries[0].held_in_another_unit);
}

#[test]
fn a_dish_already_cooked_needs_nothing_more() {
    let home = Home::new();
    home.recipe("chili", 6, &["500 g köttfärs"]);
    home.plan("2026-12-01", 6);
    home.kitchen()
        .cook(&CookRequest {
            recipe: RecipeName::new("chili").unwrap(),
            batches: 1,
            freeze: 0,
        })
        .unwrap();

    assert_eq!(home.list(), Vec::<String>::new());
}

#[test]
fn the_list_is_grouped_by_category_with_unknown_products_last() {
    let home = Home::new();
    home.recipe(
        "chili",
        6,
        &["500 g köttfärs", "1 tsk spiskummin", "2 gul lök"],
    );
    home.stock("köttfärs", "meat", "1 g");
    home.stock("gul lök", "vegetables", "1 st");
    Inventory::new(&home.store, home.clock.clone())
        .discard(ItemId(2))
        .unwrap();
    home.plan("2026-12-01", 6);

    let groups: Vec<Option<String>> = home
        .kitchen()
        .shopping_list()
        .unwrap()
        .entries
        .iter()
        .map(|entry| entry.category.as_ref().map(ToString::to_string))
        .collect();

    assert_eq!(
        groups,
        [Some("meat".to_owned()), Some("vegetables".to_owned()), None]
    );
}

#[test]
fn the_planned_amount_scales_with_the_batches() {
    let home = Home::new();
    home.recipe("chili", 4, &["500 g köttfärs"]);
    home.plan("2026-12-01", 8);

    assert_eq!(home.list(), ["1 kg köttfärs"]);
}

#[test]
fn a_dish_partly_cooked_needs_only_its_remaining_batches() {
    let home = Home::new();
    home.recipe("chili", 6, &["500 g köttfärs"]);
    home.plan("2026-12-01", 12);
    home.kitchen()
        .cook(&CookRequest {
            recipe: RecipeName::new("chili").unwrap(),
            batches: 1,
            freeze: 0,
        })
        .unwrap();

    assert_eq!(home.list(), ["500 g köttfärs"]);
}

#[test]
fn stock_that_has_expired_by_today_does_not_count_even_if_the_plan_started_earlier() {
    let home = Home::new();
    home.recipe("chili", 6, &["500 g köttfärs"]);
    home.stock("köttfärs", "meat", "500 g");
    home.plan("2026-12-01", 6);

    home.clock.0.set(date("2026-12-20"));

    assert_eq!(home.list(), ["500 g köttfärs"]);
}
