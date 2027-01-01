use std::cell::Cell;
use std::rc::Rc;

use chrono::{Days, NaiveDate};
use spantry_domain::conversion::{Conversion, ConversionError};
use spantry_domain::expiry::Location;
use spantry_domain::inventory::{
    AddItem, Category, Clock, Consumed, Inventory, InventoryError, ItemId, ItemView, ProductName,
    ShelfLife,
};
use spantry_domain::quantity::{Dimension, Quantity, QuantityError};
use spantry_sqlite::SqliteStore;

/// A clock the test moves by hand.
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

fn inventory() -> (Inventory<SqliteStore, TestClock>, TestClock) {
    let clock = TestClock(Rc::new(Cell::new(date("2026-12-01"))));
    let store = SqliteStore::open_in_memory().unwrap();
    (Inventory::new(store, clock.clone()), clock)
}

fn request(product: &str, category: Option<&str>, quantity: &str, location: Location) -> AddItem {
    AddItem {
        product: ProductName::new(product).unwrap(),
        category: category.map(|c| Category::new(c).unwrap()),
        quantity: quantity.parse().unwrap(),
        location,
        printed_best_before: None,
    }
}

fn milk() -> AddItem {
    AddItem {
        printed_best_before: Some(date("2026-12-12")),
        ..request("Mjölk", Some("dairy"), "1,5 l", Location::Fridge)
    }
}

fn quantity(text: &str) -> Quantity {
    text.parse().unwrap()
}

fn remaining(consumed: Consumed) -> ItemView {
    match consumed {
        Consumed::Remaining(view) => view,
        Consumed::Finished(item) => panic!("expected some left of {item:?}"),
    }
}

#[test]
fn an_added_item_is_listed_with_its_expiry() {
    let (inventory, _) = inventory();

    let added = inventory.add(milk()).unwrap();

    assert_eq!(inventory.list().unwrap(), vec![added.clone()]);
    assert_eq!(added.expires_on, date("2026-12-12"));
    assert_eq!(added.days_left, 11);
}

#[test]
fn the_list_puts_the_soonest_expiry_first() {
    let (inventory, _) = inventory();
    inventory
        .add(request("ris", Some("dry goods"), "1 kg", Location::Pantry))
        .unwrap();
    inventory
        .add(request("laxfilé", Some("fish"), "400 g", Location::Fridge))
        .unwrap();
    inventory.add(milk()).unwrap();

    let products: Vec<String> = inventory
        .list()
        .unwrap()
        .into_iter()
        .map(|view| view.item.product.to_string())
        .collect();

    assert_eq!(products, ["laxfilé", "mjölk", "ris"]);
}

#[test]
fn a_new_product_needs_a_category_and_a_known_product_remembers_it() {
    let (inventory, _) = inventory();

    let first = inventory.add(request("ägg", None, "12 st", Location::Fridge));
    inventory
        .add(request("ägg", Some("eggs"), "12 st", Location::Fridge))
        .unwrap();
    let again = inventory
        .add(request("Ägg ", None, "6 st", Location::Fridge))
        .unwrap();

    assert!(matches!(first, Err(InventoryError::CategoryNeeded(_))));
    assert_eq!(again.item.category, Category::new("eggs").unwrap());
}

#[test]
fn a_category_outside_the_shelf_life_table_is_refused() {
    let (inventory, _) = inventory();

    let result = inventory.add(request("mjölk", Some("diary"), "1 l", Location::Fridge));

    assert!(matches!(
        result,
        Err(InventoryError::UnknownCategory { .. })
    ));
    assert_eq!(inventory.list().unwrap(), vec![]);
}

#[test]
fn storing_where_the_category_has_no_shelf_life_is_refused() {
    let (inventory, _) = inventory();

    let result = inventory.add(request(
        "kanelbullar",
        Some("bread"),
        "6 st",
        Location::Fridge,
    ));

    assert!(matches!(
        result,
        Err(InventoryError::MissingShelfLife { .. })
    ));
    assert_eq!(inventory.list().unwrap(), vec![]);
}

#[test]
fn opening_an_item_shortens_its_expiry_to_the_opened_shelf_life() {
    let (inventory, clock) = inventory();
    let id = inventory.add(milk()).unwrap().item.id;
    clock.advance(2);

    let opened = inventory.open(id).unwrap();

    assert_eq!(opened.expires_on, date("2026-12-08"));
    assert!(matches!(
        inventory.open(id),
        Err(InventoryError::AlreadyOpened(_))
    ));
}

#[test]
fn consuming_part_of_an_item_leaves_the_rest_and_opens_it() {
    let (inventory, _) = inventory();
    let id = inventory.add(milk()).unwrap().item.id;

    let left = remaining(inventory.consume(id, Some(quantity("2 dl"))).unwrap());

    assert_eq!(left.item.quantity, quantity("13 dl"));
    assert_eq!(left.item.facts.opened_on, Some(date("2026-12-01")));
    assert_eq!(inventory.list().unwrap(), vec![left]);
}

#[test]
fn consuming_all_of_an_item_removes_it() {
    let (inventory, _) = inventory();
    let id = inventory.add(milk()).unwrap().item.id;
    let other = inventory.add(milk()).unwrap().item.id;

    let all_at_once = inventory.consume(id, None).unwrap();
    let to_the_last_drop = inventory.consume(other, Some(quantity("1,5 l"))).unwrap();

    assert!(matches!(all_at_once, Consumed::Finished(_)));
    assert!(matches!(to_the_last_drop, Consumed::Finished(_)));
    assert_eq!(inventory.list().unwrap(), vec![]);
}

#[test]
fn consuming_more_than_is_left_or_in_another_unit_changes_nothing() {
    let (inventory, _) = inventory();
    let added = inventory.add(milk()).unwrap();
    let id = added.item.id;

    let too_much = inventory.consume(id, Some(quantity("2 l")));
    let wrong_unit = inventory.consume(id, Some(quantity("100 g")));

    assert!(matches!(
        too_much,
        Err(InventoryError::Quantity(QuantityError::NotEnough { .. }))
    ));
    assert!(matches!(
        wrong_unit,
        Err(InventoryError::Conversion {
            source: ConversionError::Missing { .. },
            ..
        })
    ));
    assert_eq!(inventory.list().unwrap(), vec![added]);
}

#[test]
fn moving_to_the_freezer_counts_the_freezer_shelf_life_from_the_move() {
    let (inventory, clock) = inventory();
    let id = inventory
        .add(request("köttfärs", Some("meat"), "500 g", Location::Fridge))
        .unwrap()
        .item
        .id;
    clock.advance(1);

    let frozen = inventory.move_to(id, Location::Freezer).unwrap();

    assert_eq!(frozen.expires_on, date("2027-05-31"));
    assert!(matches!(
        inventory.move_to(id, Location::Freezer),
        Err(InventoryError::AlreadyThere(..))
    ));
}

#[test]
fn a_refused_move_leaves_the_item_where_it_was() {
    let (inventory, _) = inventory();
    let added = inventory
        .add(request("ägg", Some("eggs"), "12 st", Location::Fridge))
        .unwrap();

    let result = inventory.move_to(added.item.id, Location::Freezer);

    assert!(matches!(
        result,
        Err(InventoryError::MissingShelfLife { .. })
    ));
    assert_eq!(inventory.list().unwrap(), vec![added]);
}

#[test]
fn discarding_removes_the_item() {
    let (inventory, _) = inventory();
    let id = inventory.add(milk()).unwrap().item.id;

    inventory.discard(id).unwrap();

    assert_eq!(inventory.list().unwrap(), vec![]);
    assert!(matches!(
        inventory.discard(id),
        Err(InventoryError::ItemNotFound(ItemId(_)))
    ));
}

#[test]
fn a_changed_shelf_life_applies_to_items_already_stored() {
    let (inventory, _) = inventory();
    let id = inventory
        .add(request("gräddfil", Some("dairy"), "3 dl", Location::Fridge))
        .unwrap()
        .item
        .id;

    inventory
        .set_shelf_life(&ShelfLife {
            category: Category::new("dairy").unwrap(),
            location: Location::Fridge,
            opened: false,
            days: 14,
        })
        .unwrap();

    let listed = inventory.list().unwrap();
    assert_eq!(listed[0].item.id, id);
    assert_eq!(listed[0].expires_on, date("2026-12-15"));
}

#[test]
fn the_database_file_keeps_items_between_openings() {
    let directory = std::env::temp_dir().join("spantry-tests").join("reopened");
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("spantry.db");
    let clock = TestClock(Rc::new(Cell::new(date("2026-12-01"))));
    let added = Inventory::new(SqliteStore::open(&path).unwrap(), clock.clone())
        .add(milk())
        .unwrap();

    let reopened = Inventory::new(SqliteStore::open(&path).unwrap(), clock)
        .list()
        .unwrap();

    std::fs::remove_dir_all(&directory).unwrap();
    assert_eq!(reopened, vec![added]);
}

#[test]
fn a_product_cannot_silently_change_category() {
    let (inventory, _) = inventory();
    let eggs = inventory
        .add(request("ägg", Some("eggs"), "6 st", Location::Fridge))
        .unwrap();

    let result = inventory.add(request("ägg", Some("bread"), "6 st", Location::Pantry));

    assert!(matches!(
        result,
        Err(InventoryError::CategoryConflict { .. })
    ));
    assert_eq!(inventory.list().unwrap(), vec![eggs]);
}

#[test]
fn eating_nothing_is_refused_and_leaves_the_item_unopened() {
    let (inventory, _) = inventory();
    let added = inventory.add(milk()).unwrap();

    let result = inventory.consume(
        added.item.id,
        Some(Quantity::from_thousandths(Dimension::Volume, 0)),
    );

    assert!(matches!(result, Err(InventoryError::NothingTaken(_))));
    assert_eq!(inventory.list().unwrap(), vec![added]);
}

#[test]
fn a_can_from_the_pantry_can_be_opened_and_moved_to_the_fridge() {
    let (inventory, _) = inventory();
    let id = inventory
        .add(request("majs", Some("canned"), "1 st", Location::Pantry))
        .unwrap()
        .item
        .id;

    inventory.open(id).unwrap();
    let moved = inventory.move_to(id, Location::Fridge).unwrap();

    assert_eq!(moved.item.facts.location, Location::Fridge);
}

#[test]
fn an_id_is_never_handed_out_twice() {
    let (inventory, _) = inventory();
    let first = inventory.add(milk()).unwrap().item.id;
    inventory.consume(first, None).unwrap();

    let second = inventory.add(milk()).unwrap().item.id;

    assert_ne!(first, second);
}

#[test]
fn eating_in_another_unit_uses_the_product_conversion() {
    let (inventory, _) = inventory();
    let id = inventory
        .add(request("ägg", Some("eggs"), "12 st", Location::Fridge))
        .unwrap()
        .item
        .id;
    let egg = Conversion::new(quantity("1 st"), quantity("60 g")).unwrap();
    inventory
        .set_conversion(&ProductName::new("ägg").unwrap(), egg)
        .unwrap();

    let left = remaining(inventory.consume(id, Some(quantity("120 g"))).unwrap());

    assert_eq!(left.item.quantity, quantity("10 st"));
}

#[test]
fn a_new_conversion_between_the_same_dimensions_replaces_the_old_one() {
    let (inventory, _) = inventory();
    let eggs = ProductName::new("ägg").unwrap();

    inventory
        .set_conversion(
            &eggs,
            Conversion::new(quantity("1 st"), quantity("50 g")).unwrap(),
        )
        .unwrap();
    inventory
        .set_conversion(
            &eggs,
            Conversion::new(quantity("120 g"), quantity("2 st")).unwrap(),
        )
        .unwrap();

    let listed = inventory.conversions().unwrap();
    assert_eq!(
        listed,
        vec![(
            eggs,
            Conversion::new(quantity("120 g"), quantity("2 st")).unwrap()
        )]
    );
}

#[test]
fn an_amount_that_converts_to_nothing_is_refused() {
    let (inventory, _) = inventory();
    let added = inventory
        .add(request("ägg", Some("eggs"), "12 st", Location::Fridge))
        .unwrap();
    let egg = Conversion::new(quantity("1 st"), quantity("60 g")).unwrap();
    inventory
        .set_conversion(&ProductName::new("ägg").unwrap(), egg)
        .unwrap();

    let result = inventory.consume(
        added.item.id,
        Some(Quantity::from_thousandths(Dimension::Mass, 1)),
    );

    assert!(matches!(result, Err(InventoryError::NothingTaken(_))));
    assert_eq!(inventory.list().unwrap(), vec![added]);
}

#[test]
fn eating_all_of_an_item_in_a_converted_unit_finishes_it_despite_rounding() {
    let (inventory, _) = inventory();
    let id = inventory
        .add(request("ost", Some("dairy"), "100 g", Location::Fridge))
        .unwrap()
        .item
        .id;
    let slices = Conversion::new(quantity("3 st"), quantity("100 g")).unwrap();
    inventory
        .set_conversion(&ProductName::new("ost").unwrap(), slices)
        .unwrap();

    inventory.consume(id, Some(quantity("1 st"))).unwrap();
    inventory.consume(id, Some(quantity("1 st"))).unwrap();
    let last = inventory.consume(id, Some(quantity("1 st"))).unwrap();

    assert!(matches!(last, Consumed::Finished(_)));
    assert_eq!(inventory.list().unwrap(), vec![]);
}
