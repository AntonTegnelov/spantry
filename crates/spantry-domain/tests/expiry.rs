use chrono::NaiveDate;
use spantry_domain::expiry::{ExpiryError, Location, StorageFacts, expires_on};

fn date(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

fn facts(location: Location, printed: Option<&str>, opened_on: Option<&str>) -> StorageFacts {
    StorageFacts {
        location,
        printed_best_before: printed.map(date),
        opened_on: opened_on.map(date),
        stored_on: date("2026-12-01"),
    }
}

#[test]
fn an_unopened_item_with_a_printed_date_expires_on_that_date() {
    let item = facts(Location::Fridge, Some("2026-12-20"), None);

    assert_eq!(expires_on(&item, None), Ok(date("2026-12-20")));
}

#[test]
fn an_unopened_item_without_a_printed_date_lasts_its_shelf_life_from_storage() {
    let item = facts(Location::Pantry, None, None);

    assert_eq!(expires_on(&item, Some(30)), Ok(date("2026-12-31")));
}

#[test]
fn an_opened_item_never_outlasts_its_printed_date() {
    let soon = facts(Location::Fridge, Some("2026-12-05"), Some("2026-12-03"));
    let later = facts(Location::Fridge, Some("2026-12-30"), Some("2026-12-03"));

    assert_eq!(expires_on(&soon, Some(5)), Ok(date("2026-12-05")));
    assert_eq!(expires_on(&later, Some(5)), Ok(date("2026-12-08")));
}

#[test]
fn freezing_replaces_the_printed_date_with_the_freezer_shelf_life() {
    let item = facts(Location::Freezer, Some("2026-12-05"), None);

    assert_eq!(expires_on(&item, Some(90)), Ok(date("2027-03-01")));
}

#[test]
fn a_missing_shelf_life_is_an_error_whenever_the_rule_needs_one() {
    let needs_one = [
        facts(Location::Pantry, None, None),
        facts(Location::Fridge, Some("2026-12-20"), Some("2026-12-02")),
        facts(Location::Freezer, Some("2026-12-20"), None),
    ];

    for item in needs_one {
        assert_eq!(
            expires_on(&item, None),
            Err(ExpiryError::MissingShelfLife),
            "{item:?}"
        );
    }
}

#[test]
fn locations_parse_from_english_and_swedish_names() {
    for (text, location) in [
        ("fridge", Location::Fridge),
        ("kyl", Location::Fridge),
        ("freezer", Location::Freezer),
        ("frys", Location::Freezer),
        ("pantry", Location::Pantry),
        ("skafferi", Location::Pantry),
    ] {
        assert_eq!(text.parse::<Location>(), Ok(location), "{text}");
    }
    assert!("garage".parse::<Location>().is_err());
}
