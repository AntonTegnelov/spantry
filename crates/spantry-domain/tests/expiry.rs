use chrono::NaiveDate;
use spantry_domain::expiry::{ExpiryError, Location, ShelfLifeDays, StorageFacts, expires_on};

fn days(unopened: Option<u32>, opened: Option<u32>) -> ShelfLifeDays {
    ShelfLifeDays { unopened, opened }
}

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

    assert_eq!(expires_on(&item, days(None, None)), Ok(date("2026-12-20")));
}

#[test]
fn an_unopened_item_without_a_printed_date_lasts_its_shelf_life_from_storage() {
    let item = facts(Location::Pantry, None, None);

    assert_eq!(
        expires_on(&item, days(Some(30), None)),
        Ok(date("2026-12-31"))
    );
}

#[test]
fn an_opened_item_never_outlasts_its_printed_date() {
    let soon = facts(Location::Fridge, Some("2026-12-05"), Some("2026-12-03"));
    let later = facts(Location::Fridge, Some("2026-12-30"), Some("2026-12-03"));

    assert_eq!(
        expires_on(&soon, days(None, Some(5))),
        Ok(date("2026-12-05"))
    );
    assert_eq!(
        expires_on(&later, days(None, Some(5))),
        Ok(date("2026-12-08"))
    );
}

#[test]
fn freezing_replaces_the_printed_date_with_the_freezer_shelf_life() {
    let item = facts(Location::Freezer, Some("2026-12-05"), None);

    assert_eq!(
        expires_on(&item, days(Some(90), None)),
        Ok(date("2027-03-01"))
    );
}

#[test]
fn a_missing_shelf_life_is_an_error_whenever_the_rule_needs_one() {
    let needs_one = [
        facts(Location::Pantry, None, None),
        facts(Location::Fridge, Some("2026-12-20"), Some("2026-12-02")),
        facts(Location::Freezer, Some("2026-12-20"), None),
    ];

    for item in needs_one {
        assert!(
            matches!(
                expires_on(&item, days(None, None)),
                Err(ExpiryError::MissingShelfLife { .. })
            ),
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

#[test]
fn opening_never_makes_an_item_last_longer_than_it_would_have_unopened() {
    let leftovers = facts(Location::Fridge, None, Some("2026-12-03"));

    assert_eq!(
        expires_on(&leftovers, days(Some(3), Some(3))),
        Ok(date("2026-12-04"))
    );
}

#[test]
fn a_shelf_life_beyond_the_calendar_is_an_error_not_a_crash() {
    let item = facts(Location::Pantry, None, None);

    assert_eq!(
        expires_on(&item, days(Some(u32::MAX), None)),
        Err(ExpiryError::OutOfRange)
    );
}
