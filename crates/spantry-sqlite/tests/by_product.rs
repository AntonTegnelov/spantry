//! Eating and taking out by product name, as speech and sensors do.

use std::cell::Cell;
use std::rc::Rc;

use chrono::NaiveDate;
use spantry_domain::conversion::Conversion;
use spantry_domain::expiry::Location;
use spantry_domain::inventory::{
    AddItem, Category, Clock, Inventory, InventoryError, ItemId, ProductName, Store,
};
use spantry_domain::quantity::Quantity;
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

fn name(text: &str) -> ProductName {
    ProductName::new(text).unwrap()
}

fn inventory() -> Inventory<SqliteStore, TestClock> {
    let clock = TestClock(Rc::new(Cell::new(date("2026-12-01"))));
    Inventory::new(SqliteStore::open_in_memory().unwrap(), clock)
}

fn stock(
    inventory: &Inventory<SqliteStore, TestClock>,
    product: &str,
    category: &str,
    amount: &str,
    location: Location,
    best_before: Option<&str>,
) {
    inventory
        .add(AddItem {
            product: name(product),
            category: Some(Category::new(category).unwrap()),
            quantity: quantity(amount),
            location,
            printed_best_before: best_before.map(date),
        })
        .unwrap();
}

/// What is stored of `product`, as (amount, place, expiry) in list order.
fn holding(
    inventory: &Inventory<SqliteStore, TestClock>,
    product: &str,
) -> Vec<(String, Location, NaiveDate)> {
    inventory
        .list()
        .unwrap()
        .into_iter()
        .filter(|view| view.item.product == name(product))
        .map(|view| {
            (
                view.item.quantity.to_string(),
                view.item.facts.location,
                view.expires_on,
            )
        })
        .collect()
}

#[test]
fn eating_without_an_amount_takes_one_portion_from_the_soonest_expiring_lot() {
    let inventory = inventory();
    stock(
        &inventory,
        "chili",
        "cooked",
        "4 st",
        Location::Freezer,
        None,
    );
    stock(
        &inventory,
        "chili",
        "cooked",
        "2 st",
        Location::Fridge,
        None,
    );

    let left = inventory.eat_product(&name("chili"), None).unwrap();

    assert_eq!(left.len(), 2);
    assert_eq!(
        holding(&inventory, "chili"),
        [
            ("1 st".to_owned(), Location::Fridge, date("2026-12-04")),
            ("4 st".to_owned(), Location::Freezer, date("2027-03-01")),
        ]
    );
}

#[test]
fn eating_more_than_one_lot_holds_continues_into_the_next() {
    let inventory = inventory();
    stock(
        &inventory,
        "mjölk",
        "dairy",
        "1 dl",
        Location::Fridge,
        Some("2026-12-05"),
    );
    stock(
        &inventory,
        "mjölk",
        "dairy",
        "1 l",
        Location::Fridge,
        Some("2026-12-10"),
    );

    inventory
        .eat_product(&name("mjölk"), Some(quantity("3 dl")))
        .unwrap();

    assert_eq!(
        holding(&inventory, "mjölk"),
        [("8 dl".to_owned(), Location::Fridge, date("2026-12-06"))]
    );
}

#[test]
fn eating_counts_stock_through_the_product_conversion() {
    let inventory = inventory();
    stock(&inventory, "ägg", "eggs", "6 st", Location::Fridge, None);
    inventory
        .set_conversion(
            &name("ägg"),
            Conversion::new(quantity("1 st"), quantity("60 g")).unwrap(),
        )
        .unwrap();

    inventory
        .eat_product(&name("ägg"), Some(quantity("120 g")))
        .unwrap();

    assert_eq!(holding(&inventory, "ägg")[0].0, "4 st");
}

#[test]
fn eating_more_than_is_stored_is_refused_and_changes_nothing() {
    let inventory = inventory();
    stock(
        &inventory,
        "mjölk",
        "dairy",
        "1 dl",
        Location::Fridge,
        Some("2026-12-05"),
    );
    stock(
        &inventory,
        "mjölk",
        "dairy",
        "2 dl",
        Location::Fridge,
        Some("2026-12-10"),
    );

    let result = inventory.eat_product(&name("mjölk"), Some(quantity("5 dl")));

    assert!(
        matches!(result, Err(InventoryError::NotEnoughStored { ref short, .. }) if *short == quantity("2 dl")),
        "{result:?}"
    );
    assert_eq!(holding(&inventory, "mjölk").len(), 2);
}

#[test]
fn taking_out_removes_the_soonest_expiring_whole_item_from_the_given_place() {
    let inventory = inventory();
    stock(
        &inventory,
        "smör",
        "dairy",
        "500 g",
        Location::Freezer,
        None,
    );
    stock(
        &inventory,
        "smör",
        "dairy",
        "250 g",
        Location::Fridge,
        Some("2026-12-20"),
    );
    stock(
        &inventory,
        "smör",
        "dairy",
        "500 g",
        Location::Fridge,
        Some("2026-12-10"),
    );

    let taken = inventory
        .take_out(&name("smör"), Some(Location::Fridge))
        .unwrap();

    assert_eq!(taken.quantity, quantity("500 g"));
    assert_eq!(taken.facts.location, Location::Fridge);
    assert_eq!(holding(&inventory, "smör").len(), 2);
}

#[test]
fn taking_out_from_a_place_that_holds_none_is_refused() {
    let inventory = inventory();
    stock(
        &inventory,
        "smör",
        "dairy",
        "500 g",
        Location::Freezer,
        None,
    );

    let result = inventory.take_out(&name("smör"), Some(Location::Fridge));

    assert!(
        matches!(
            result,
            Err(InventoryError::NoneStored {
                location: Some(Location::Fridge),
                ..
            })
        ),
        "{result:?}"
    );
}

#[test]
fn eating_a_product_that_is_not_stored_says_none_is_stored() {
    let inventory = inventory();

    let result = inventory.eat_product(&name("chilli"), None);

    assert!(
        matches!(
            result,
            Err(InventoryError::NoneStored { location: None, .. })
        ),
        "{result:?}"
    );
}

#[test]
fn eating_a_portion_of_a_product_kept_by_weight_asks_for_a_portion_size() {
    let inventory = inventory();
    stock(&inventory, "mjölk", "dairy", "1 l", Location::Fridge, None);

    let result = inventory.eat_product(&name("mjölk"), None);

    assert!(
        matches!(result, Err(InventoryError::NoPortionSize(_))),
        "{result:?}"
    );
    assert_eq!(holding(&inventory, "mjölk")[0].0, "1 l");
}

#[test]
fn removing_an_item_that_is_already_gone_reports_that_nothing_was_removed() {
    let store = SqliteStore::open_in_memory().unwrap();

    let removed = store.remove_item(ItemId(7)).unwrap();

    assert!(!removed);
}
