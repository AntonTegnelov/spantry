use rusqlite::Connection;
use spantry_domain::inventory::Store;
use spantry_domain::quantity::Quantity;
use spantry_sqlite::SqliteStore;

#[test]
fn amounts_stored_in_whole_units_keep_their_size_after_the_move_to_thousandths() {
    let directory = std::env::temp_dir().join("spantry-tests").join("migration");
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("spantry.db");
    let old = Connection::open(&path).unwrap();
    old.execute_batch(include_str!("../migrations/001_inventory.sql"))
        .unwrap();
    old.execute_batch(include_str!("../migrations/002_seed_shelf_life.sql"))
        .unwrap();
    old.execute_batch(
        "PRAGMA user_version = 2;
         INSERT INTO products (name, category) VALUES ('köttfärs', 'meat');
         INSERT INTO items (product, amount, unit, location, stored_on)
         VALUES ('köttfärs', 500, 'g', 'fridge', '2026-12-01');",
    )
    .unwrap();
    drop(old);

    let items = SqliteStore::open(&path).unwrap().items().unwrap();

    std::fs::remove_dir_all(&directory).unwrap();
    assert_eq!(items[0].quantity, "500 g".parse::<Quantity>().unwrap());
}
