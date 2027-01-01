use std::cell::Cell;
use std::rc::Rc;

use chrono::{Days, NaiveDate};
use spantry_domain::conversion::Conversion;
use spantry_domain::expiry::Location;
use spantry_domain::inventory::{
    AddItem, Category, Clock, Inventory, ItemView, ProductName, ShelfLife,
};
use spantry_domain::kitchen::{CookRequest, Demand, Kitchen, KitchenError};
use spantry_domain::quantity::Quantity;
use spantry_domain::recipe::{Cookbook, Ingredient, Recipe, RecipeName, Tag};
use spantry_sqlite::SqliteStore;

#[derive(Clone)]
struct TestClock(Rc<Cell<NaiveDate>>);

impl TestClock {
    fn advance(&self, days: u64) {
        self.0.set(self.0.get() + Days::new(days));
    }
}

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

fn name(text: &str) -> RecipeName {
    RecipeName::new(text).unwrap()
}

/// A store with the kitchen, inventory and cookbook over it, starting on 2026-12-01.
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

    fn inventory(&self) -> Inventory<&SqliteStore, TestClock> {
        Inventory::new(&self.store, self.clock.clone())
    }

    fn stock(
        &self,
        product: &str,
        category: &str,
        amount: &str,
        best_before: Option<&str>,
    ) -> ItemView {
        self.inventory()
            .add(AddItem {
                product: ProductName::new(product).unwrap(),
                category: Some(Category::new(category).unwrap()),
                quantity: quantity(amount),
                location: Location::Fridge,
                printed_best_before: best_before.map(date),
            })
            .unwrap()
    }

    fn recipe(&self, title: &str, portions: u32, ingredients: &[&str]) {
        let ingredients: Vec<Ingredient> = ingredients
            .iter()
            .map(|text| text.parse().unwrap())
            .collect();
        let cookbook = Cookbook::new(&self.store);
        cookbook
            .add(Recipe::new(name(title), portions, [Tag::Batch], ingredients).unwrap())
            .unwrap();
        cookbook.add_to_rotation(&name(title)).unwrap();
    }

    fn holding(&self, product: &str) -> Vec<(Quantity, Location)> {
        self.inventory()
            .list()
            .unwrap()
            .into_iter()
            .filter(|view| view.item.product.as_str() == product)
            .map(|view| (view.item.quantity, view.item.facts.location))
            .collect()
    }
}

fn cook(recipe: &str, batches: u32, freeze: u32) -> CookRequest {
    CookRequest {
        recipe: name(recipe),
        batches,
        freeze,
    }
}

#[test]
fn cooking_uses_the_soonest_expiring_stock_first_and_stores_the_portions() {
    let home = Home::new();
    home.stock("köttfärs", "meat", "500 g", Some("2026-12-10"));
    home.stock("köttfärs", "meat", "500 g", Some("2026-12-03"));
    home.recipe("chili", 6, &["700 g köttfärs"]);

    let cooked = home.kitchen().cook(&cook("chili", 1, 0)).unwrap();

    assert_eq!(
        home.holding("köttfärs"),
        vec![(quantity("300 g"), Location::Fridge)]
    );
    assert_eq!(
        home.holding("chili"),
        vec![(quantity("6 st"), Location::Fridge)]
    );
    assert_eq!(cooked.missing, vec![]);
}

#[test]
fn frozen_portions_are_stored_apart_from_the_fresh_ones() {
    let home = Home::new();
    home.recipe("chili", 6, &["700 g köttfärs"]);

    home.kitchen().cook(&cook("chili", 2, 8)).unwrap();

    assert_eq!(
        home.holding("chili"),
        vec![
            (quantity("4 st"), Location::Fridge),
            (quantity("8 st"), Location::Freezer)
        ]
    );
}

#[test]
fn what_is_not_in_stock_is_reported_and_the_cooking_still_counts() {
    let home = Home::new();
    home.stock("köttfärs", "meat", "500 g", None);
    home.recipe("chili", 6, &["700 g köttfärs", "½ tsk salt"]);

    let cooked = home.kitchen().cook(&cook("chili", 1, 0)).unwrap();

    let missing: Vec<String> = cooked
        .missing
        .iter()
        .map(|m| format!("{} {}", m.quantity, m.product))
        .collect();
    assert_eq!(missing, ["200 g köttfärs", "2,5 ml salt"]);
    assert_eq!(home.holding("köttfärs"), vec![]);
    assert_eq!(
        home.kitchen().rotation().unwrap(),
        vec![(name("chili"), Some(date("2026-12-01")))]
    );
}

#[test]
fn an_ingredient_in_another_unit_is_taken_through_the_conversion() {
    let home = Home::new();
    home.stock("ägg", "eggs", "12 st", None);
    let egg = Conversion::new(quantity("1 st"), quantity("60 g")).unwrap();
    home.inventory()
        .set_conversion(&ProductName::new("ägg").unwrap(), egg)
        .unwrap();
    home.recipe("pannkakor", 4, &["180 g ägg"]);

    home.kitchen().cook(&cook("pannkakor", 1, 0)).unwrap();

    assert_eq!(
        home.holding("ägg"),
        vec![(quantity("9 st"), Location::Fridge)]
    );
}

#[test]
fn freezing_more_portions_than_are_cooked_is_refused_before_anything_changes() {
    let home = Home::new();
    home.stock("köttfärs", "meat", "500 g", None);
    home.recipe("chili", 6, &["500 g köttfärs"]);

    let result = home.kitchen().cook(&cook("chili", 1, 7));

    assert!(matches!(
        result,
        Err(KitchenError::FreezingMoreThanCooked { .. })
    ));
    assert_eq!(
        home.holding("köttfärs"),
        vec![(quantity("500 g"), Location::Fridge)]
    );
}

#[test]
fn the_rotation_shows_when_each_dish_was_last_cooked() {
    let home = Home::new();
    home.recipe("chili", 6, &["500 g köttfärs"]);
    home.recipe("lasagne", 6, &["500 g köttfärs"]);
    home.kitchen().cook(&cook("chili", 1, 0)).unwrap();
    home.clock.advance(5);
    home.kitchen().cook(&cook("chili", 1, 0)).unwrap();

    let rotation = home.kitchen().rotation().unwrap();

    assert_eq!(
        rotation,
        vec![
            (name("chili"), Some(date("2026-12-06"))),
            (name("lasagne"), None)
        ]
    );
}

fn week(portions: u32) -> Demand {
    Demand {
        start: date("2026-12-01"),
        days: 7,
        portions,
    }
}

#[test]
fn portions_already_in_stock_cover_demand_before_anything_is_cooked() {
    let home = Home::new();
    home.recipe("chili", 6, &["500 g köttfärs"]);
    home.kitchen().cook(&cook("chili", 2, 9)).unwrap();

    let plan = home.kitchen().plan(week(10)).unwrap();

    assert_eq!(plan.from_stock, 10);
    assert_eq!(plan.cooking, vec![]);
}

#[test]
fn the_plan_prefers_a_dish_that_uses_food_about_to_expire() {
    let home = Home::new();
    home.recipe("chili", 6, &["500 g köttfärs"]);
    home.recipe("fiskgratäng", 6, &["400 g torsk"]);
    home.stock("torsk", "fish", "400 g", None);

    let plan = home.kitchen().plan(week(5)).unwrap();

    let dishes: Vec<&RecipeName> = plan.cooking.iter().map(|c| &c.recipe).collect();
    assert_eq!(dishes, [&name("fiskgratäng")]);
}

#[test]
fn otherwise_the_plan_prefers_the_dish_cooked_longest_ago() {
    let home = Home::new();
    home.recipe("chili", 6, &["500 g köttfärs"]);
    home.recipe("lasagne", 6, &["500 g köttfärs"]);
    home.kitchen().cook(&cook("lasagne", 1, 0)).unwrap();
    home.inventory()
        .discard(home.inventory().list().unwrap()[0].item.id)
        .unwrap();

    let plan = home.kitchen().plan(week(5)).unwrap();

    let dishes: Vec<&RecipeName> = plan.cooking.iter().map(|c| &c.recipe).collect();
    assert_eq!(dishes, [&name("chili")]);
}

#[test]
fn a_large_demand_cooks_every_dish_in_turn_and_freezes_what_the_fridge_cannot_keep() {
    let home = Home::new();
    home.recipe("chili", 4, &["500 g köttfärs"]);
    home.recipe("lasagne", 4, &["500 g köttfärs"]);

    let plan = home.kitchen().plan(week(14)).unwrap();

    let batches: u32 = plan.cooking.iter().map(|c| c.batches).sum();
    let portions: u32 = plan.cooking.iter().map(|c| c.portions).sum();
    let frozen: u32 = plan.cooking.iter().map(|c| c.freeze).sum();
    assert_eq!(batches, 4);
    assert_eq!(portions, 16);
    assert_eq!(frozen, 8);
}

#[test]
fn demand_without_a_rotation_to_cook_from_is_an_error() {
    let home = Home::new();

    let result = home.kitchen().plan(week(5));

    assert!(matches!(result, Err(KitchenError::EmptyRotation)));
}

#[test]
fn cooking_a_planned_dish_marks_it_done_in_the_saved_plan() {
    let home = Home::new();
    home.recipe("chili", 6, &["500 g köttfärs"]);
    home.kitchen().plan(week(5)).unwrap();

    home.kitchen().cook(&cook("chili", 1, 0)).unwrap();

    let saved = home.kitchen().current_plan().unwrap().unwrap();
    assert!(saved.cooking[0].is_done());
}

#[test]
fn a_cooking_that_fails_halfway_leaves_the_stock_untouched() {
    let home = Home::new();
    home.inventory()
        .set_shelf_life(&ShelfLife {
            category: Category::new("spices").unwrap(),
            location: Location::Fridge,
            opened: false,
            days: 30,
        })
        .unwrap();
    home.stock("köttfärs", "meat", "500 g", None);
    home.stock("chilipasta", "spices", "100 g", None);
    home.recipe("chili", 6, &["500 g köttfärs", "10 g chilipasta"]);

    let result = home.kitchen().cook(&cook("chili", 1, 0));

    assert!(result.is_err());
    assert_eq!(
        home.holding("köttfärs"),
        vec![(quantity("500 g"), Location::Fridge)]
    );
    assert_eq!(home.holding("chili"), vec![]);
}

#[test]
fn an_amount_too_small_for_the_stored_unit_does_not_stop_the_cooking() {
    let home = Home::new();
    home.stock("buljong", "condiments", "1 st", None);
    let cube = Conversion::new(quantity("1 st"), quantity("1 l")).unwrap();
    home.inventory()
        .set_conversion(&ProductName::new("buljong").unwrap(), cube)
        .unwrap();
    home.recipe("soppa", 4, &["0,4 ml buljong"]);

    let cooked = home.kitchen().cook(&cook("soppa", 1, 0));

    assert!(cooked.is_ok(), "{cooked:?}");
}

#[test]
fn fridge_portions_only_count_for_the_days_before_they_expire() {
    let home = Home::new();
    home.recipe("chili", 6, &["500 g köttfärs"]);
    home.kitchen().cook(&cook("chili", 1, 0)).unwrap();

    let plan = home.kitchen().plan(week(14)).unwrap();

    assert_eq!(plan.from_stock, 6);
    let later = home
        .kitchen()
        .plan(Demand {
            start: date("2026-12-04"),
            days: 7,
            portions: 14,
        })
        .unwrap();
    assert_eq!(later.from_stock, 2);
}

#[test]
fn food_that_has_already_expired_does_not_pull_its_dish_forward() {
    let home = Home::new();
    home.recipe("chili", 6, &["500 g köttfärs"]);
    home.recipe("fiskgratäng", 6, &["400 g torsk"]);
    home.stock("torsk", "fish", "400 g", None);
    home.clock.advance(5);

    let plan = home
        .kitchen()
        .plan(Demand {
            start: date("2026-12-06"),
            days: 7,
            portions: 5,
        })
        .unwrap();

    let dishes: Vec<&RecipeName> = plan.cooking.iter().map(|c| &c.recipe).collect();
    assert_eq!(dishes, [&name("chili")]);
}

#[test]
fn a_demand_beyond_what_can_be_counted_is_refused_at_once() {
    let home = Home::new();
    home.recipe("chili", 6, &["500 g köttfärs"]);

    let result = home.kitchen().plan(week(u32::MAX));

    assert!(matches!(result, Err(KitchenError::TooLarge(_))));
}

#[test]
fn cooking_fewer_batches_than_planned_leaves_the_rest_to_cook() {
    let home = Home::new();
    home.recipe("chili", 6, &["500 g köttfärs"]);
    home.kitchen().plan(week(12)).unwrap();

    home.kitchen().cook(&cook("chili", 1, 0)).unwrap();

    let saved = home.kitchen().current_plan().unwrap().unwrap();
    assert_eq!(
        (saved.cooking[0].batches, saved.cooking[0].batches_cooked),
        (2, 1)
    );
    assert!(!saved.cooking[0].is_done());
}

#[test]
fn a_removed_recipe_leaves_the_plan() {
    let home = Home::new();
    home.recipe("chili", 6, &["500 g köttfärs"]);
    home.kitchen().plan(week(6)).unwrap();

    Cookbook::new(&home.store).remove(&name("chili")).unwrap();

    assert_eq!(
        home.kitchen().current_plan().unwrap().unwrap().cooking,
        vec![]
    );
}

fn bacon_and_eggs(home: &Home) {
    let recipe = Recipe::new(
        name("bacon och ägg"),
        2,
        [Tag::Solo],
        vec!["140 g bacon".parse().unwrap()],
    )
    .unwrap()
    .with_byproducts(vec!["½ dl baconfett (condiments)".parse().unwrap()])
    .unwrap();
    Cookbook::new(&home.store).add(recipe).unwrap();
}

#[test]
fn cooking_stores_the_byproducts_of_every_batch_and_names_the_recipes_that_use_them() {
    let home = Home::new();
    bacon_and_eggs(&home);
    home.recipe("stekt potatis", 2, &["500 g potatis", "1 msk baconfett"]);

    let cooked = home.kitchen().cook(&cook("bacon och ägg", 2, 0)).unwrap();

    let [fat] = cooked.byproducts.as_slice() else {
        panic!("expected one by-product: {:?}", cooked.byproducts);
    };
    assert_eq!(fat.view.item.category.as_str(), "condiments");
    assert_eq!(fat.view.expires_on, date("2026-12-01") + Days::new(180));
    assert_eq!(fat.used_in, [name("stekt potatis")]);
    assert_eq!(
        home.holding("baconfett"),
        [(quantity("1 dl"), Location::Fridge)]
    );
}

#[test]
fn a_byproduct_already_stored_under_another_category_keeps_that_category() {
    let home = Home::new();
    bacon_and_eggs(&home);
    home.stock("baconfett", "meat", "1 dl", None);

    let cooked = home.kitchen().cook(&cook("bacon och ägg", 1, 0)).unwrap();

    assert_eq!(cooked.byproducts[0].view.item.category.as_str(), "meat");
}
