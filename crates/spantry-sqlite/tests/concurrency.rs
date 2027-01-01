use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use spantry_domain::conversion::Conversion;
use spantry_domain::inventory::{ProductName, Store, StoreError};
use spantry_sqlite::SqliteStore;

fn database(name: &str) -> PathBuf {
    let directory = std::env::temp_dir().join("spantry-tests").join(name);
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    directory.join("spantry.db")
}

#[test]
fn a_write_waits_for_another_connection_to_finish_writing() {
    let path = database("busy");
    let first = SqliteStore::open(&path).unwrap();
    let egg = ProductName::new("ägg").unwrap();
    let conversion = Conversion::new("1 st".parse().unwrap(), "60 g".parse().unwrap()).unwrap();

    let second = first.atomically(|| {
        first.set_conversion(&egg, conversion)?;
        let path = path.clone();
        let second = thread::spawn(move || {
            let store = SqliteStore::open(&path).unwrap();
            store.set_conversion(&ProductName::new("mjöl").unwrap(), conversion)
        });
        thread::sleep(Duration::from_millis(200));
        Ok::<_, StoreError>(second)
    });

    let written = second.unwrap().join().unwrap();
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    assert!(written.is_ok(), "{written:?}");
}
