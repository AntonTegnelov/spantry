use std::cell::RefCell;
use std::num::NonZeroU32;
use std::sync::Mutex;

use chrono::{NaiveDate, NaiveDateTime};
use spantry_domain::expiry::Location;
use spantry_domain::inventory::{AddItem, Category, Clock, Inventory, ProductName, ShelfLife};
use spantry_domain::quantity::Quantity;
use spantry_domain::receipt::{
    Answer, Care, Food, Lender, Line, LineState, Ore, Photo, PhotoError, ReadLine, ReaderError,
    Reading, ReceiptError, ReceiptReader, Receipts, TakenIn, Vocabulary, take_in,
};
use spantry_sqlite::SqliteStore;

struct FixedClock;

impl Clock for FixedClock {
    fn today(&self) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 1).unwrap()
    }
}

/// Gives the prepared readings in order, and notes how each was asked for.
struct Scripted {
    readings: Mutex<Vec<Reading>>,
    asked: Mutex<Vec<Care>>,
}

impl ReceiptReader for Scripted {
    #[expect(
        clippy::unused_async_trait_impl,
        reason = "the prepared answer is there at once"
    )]
    async fn read(&self, _: &Photo, _: &Vocabulary, care: Care) -> Result<Reading, ReaderError> {
        self.asked.lock().unwrap().push(care);
        Ok(self.readings.lock().unwrap().remove(0))
    }
}

/// A home with milk in it, so that milk is a known product.
struct Home {
    store: SqliteStore,
    photos: RefCell<u8>,
}

impl Lender for Home {
    type Store = SqliteStore;

    fn lend<T>(&self, work: impl FnOnce(&SqliteStore) -> T) -> T {
        work(&self.store)
    }
}

impl Home {
    fn new() -> Self {
        let home = Home {
            store: SqliteStore::open_in_memory().unwrap(),
            photos: RefCell::new(0),
        };
        Inventory::new(&home.store, FixedClock)
            .add(AddItem {
                product: product("mjölk"),
                category: Some(category("dairy")),
                quantity: amount("1 l"),
                location: Location::Fridge,
                printed_best_before: None,
            })
            .unwrap();
        home
    }

    fn receipts(&self) -> Receipts<&SqliteStore, FixedClock> {
        Receipts::new(&self.store, FixedClock)
    }

    /// How much of a product is in stock, as one text per item.
    fn stock(&self, name: &str) -> Vec<String> {
        let views = Inventory::new(&self.store, FixedClock).list().unwrap();
        views
            .iter()
            .filter(|view| view.item.product == product(name))
            .map(|view| format!("{} {}", view.item.quantity, view.item.facts.location))
            .collect()
    }

    /// Takes in a new photo that is read as `readings`, in order.
    fn take(&self, readings: Vec<Reading>) -> (TakenIn, Vec<Care>) {
        *self.photos.borrow_mut() += 1;
        self.take_photo(*self.photos.borrow(), readings).unwrap()
    }

    fn take_photo(
        &self,
        number: u8,
        readings: Vec<Reading>,
    ) -> Result<(TakenIn, Vec<Care>), ReceiptError> {
        let reader = Scripted {
            readings: Mutex::new(readings),
            asked: Mutex::new(Vec::new()),
        };
        let photo = Photo::new(vec![0xff, 0xd8, 0xff, number]).unwrap();
        let taken_in = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(take_in(self, &FixedClock, &reader, &photo))?;
        Ok((taken_in, reader.asked.into_inner().unwrap()))
    }
}

fn product(name: &str) -> ProductName {
    ProductName::new(name).unwrap()
}

fn category(name: &str) -> Category {
    Category::new(name).unwrap()
}

fn amount(text: &str) -> Quantity {
    text.parse().unwrap()
}

fn food(name: &str, kind: &str, count: u32, pack: Option<&str>) -> Food {
    Food {
        product: product(name),
        category: Some(category(kind)),
        count: NonZeroU32::new(count).unwrap(),
        pack: pack.map(amount),
        location: Some(Location::Fridge),
    }
}

fn line(printed: &str, ore: i64, food: impl Into<Option<Food>>) -> ReadLine {
    ReadLine {
        printed: printed.to_owned(),
        price: Ore(ore),
        food: food.into(),
    }
}

/// A reading whose total is what the lines sum to.
fn reading(lines: Vec<ReadLine>) -> Reading {
    Reading {
        shop: Some("Testbutiken".to_owned()),
        bought_at: None,
        total: lines.iter().map(|line| line.price).sum(),
        lines,
    }
}

fn states(lines: &[Line]) -> Vec<LineState> {
    lines.iter().map(|line| line.entry.state).collect()
}

#[test]
fn known_food_is_stocked_new_food_waits_and_the_rest_is_skipped() {
    let home = Home::new();

    let (taken_in, asked) = home.take(vec![reading(vec![
        line("MJÖLK 1,5L", 3980, food("mjölk", "dairy", 2, Some("1,5 l"))),
        line("FETAOST", 2990, food("fetaost", "cheese", 1, Some("150 g"))),
        line("PANT", 200, None::<Food>),
    ])]);

    assert!(!taken_in.known);
    assert_eq!(asked, [Care::Quick]);
    assert_eq!(
        states(&taken_in.receipt.lines),
        [LineState::Stocked, LineState::Waiting, LineState::Skipped]
    );
    assert_eq!(home.stock("mjölk"), ["1 l fridge", "3 l fridge"]);
    assert_eq!(home.stock("fetaost"), [""; 0]);
}

#[test]
fn a_receipt_that_does_not_add_up_is_read_again_thoroughly() {
    let home = Home::new();
    let right = reading(vec![line(
        "MJÖLK",
        1990,
        food("mjölk", "dairy", 1, Some("1 l")),
    )]);
    let wrong = Reading {
        total: Ore(9999),
        ..right.clone()
    };

    let (taken_in, asked) = home.take(vec![wrong, right]);

    assert_eq!(asked, [Care::Quick, Care::Thorough]);
    assert!(taken_in.receipt.adds_up);
    assert_eq!(states(&taken_in.receipt.lines), [LineState::Stocked]);
}

#[test]
fn all_food_waits_when_no_reading_adds_up() {
    let home = Home::new();
    let wrong = Reading {
        total: Ore(9999),
        ..reading(vec![line(
            "MJÖLK",
            1990,
            food("mjölk", "dairy", 1, Some("1 l")),
        )])
    };

    let (taken_in, _) = home.take(vec![wrong.clone(), wrong]);

    assert!(!taken_in.receipt.adds_up);
    assert_eq!(states(&taken_in.receipt.lines), [LineState::Waiting]);
    assert_eq!(home.stock("mjölk"), ["1 l fridge"]);
}

#[test]
fn the_same_photo_or_purchase_is_taken_in_once() {
    let home = Home::new();
    let bought = Reading {
        bought_at: NaiveDateTime::parse_from_str("2026-12-01T17:05", "%Y-%m-%dT%H:%M").ok(),
        ..reading(vec![line(
            "MJÖLK",
            1990,
            food("mjölk", "dairy", 1, Some("2 l")),
        )])
    };

    let (first, _) = home.take_photo(1, vec![bought.clone()]).unwrap();
    let (same_photo, asked) = home.take_photo(1, vec![]).unwrap();
    let (same_purchase, _) = home.take_photo(2, vec![bought]).unwrap();

    assert_eq!(asked, []);
    assert!(same_photo.known && same_purchase.known);
    assert_eq!(same_photo.receipt, first.receipt);
    assert_eq!(same_purchase.receipt, first.receipt);
    assert_eq!(home.stock("mjölk"), ["1 l fridge", "2 l fridge"]);
}

#[test]
fn an_answer_is_asked_for_once() {
    let home = Home::new();
    // The shop does not print how much a pack holds.
    let feta = |count| line("Fetaost  Patros", 2990, food("ost", "cheese", count, None));
    let (first, _) = home.take(vec![reading(vec![feta(2), feta(1)])]);
    let waiting = first.receipt.lines[0].id;

    let refused = home.receipts().accept(waiting, Answer::default());
    let answer = Answer {
        product: Some(product("fetaost")),
        category: Some(category("cheese")),
        quantity: Some(amount("300 g")),
        location: Some(Location::Freezer),
    };
    Inventory::new(&home.store, FixedClock)
        .set_shelf_life(&ShelfLife {
            category: category("cheese"),
            location: Location::Freezer,
            opened: false,
            days: 90,
        })
        .unwrap();
    let changed = home.receipts().accept(waiting, answer).unwrap();
    let (second, _) = home.take(vec![reading(vec![feta(3)])]);

    assert!(matches!(refused, Err(ReceiptError::QuantityNeeded(_))));
    // The other line with the same text follows the answer.
    assert_eq!(states(&changed), [LineState::Stocked, LineState::Stocked]);
    assert_eq!(states(&second.receipt.lines), [LineState::Stocked]);
    assert_eq!(
        home.stock("fetaost"),
        ["300 g freezer", "150 g freezer", "450 g freezer"]
    );
}

#[test]
fn a_skipped_text_stays_out_until_it_is_accepted() {
    let home = Home::new();
    let candy = || line("LÖSGODIS", 1500, food("godis", "dairy", 1, Some("200 g")));
    let (first, _) = home.take(vec![reading(vec![candy()])]);
    let id = first.receipt.lines[0].id;

    home.receipts().skip(id).unwrap();
    let (second, _) = home.take(vec![reading(vec![
        candy(),
        line("PÅSE", 300, None::<Food>),
    ])]);
    let accepted = home.receipts().accept(id, Answer::default()).unwrap();
    let again = home.receipts().accept(id, Answer::default());

    assert_eq!(
        states(&second.receipt.lines),
        [LineState::Skipped, LineState::Skipped]
    );
    assert_eq!(states(&accepted), [LineState::Stocked]);
    assert!(matches!(again, Err(ReceiptError::AlreadyStocked(_))));
    assert_eq!(home.stock("godis"), ["200 g fridge"]);
}

#[test]
fn a_photo_of_something_else_stores_nothing() {
    let home = Home::new();

    let refused = home.take_photo(1, vec![reading(vec![])]);

    assert!(matches!(refused, Err(ReceiptError::NothingBought)));
    assert_eq!(home.receipts().waiting().unwrap(), []);
}

#[test]
fn only_images_that_can_be_read_are_photos() {
    assert_eq!(
        Photo::new(b"\0\0\0\x18ftypheic".to_vec()),
        Err(PhotoError::UnknownFormat)
    );
    let mut large = vec![0xff, 0xd8, 0xff];
    large.resize(Photo::MAX_BYTES + 1, 0);
    assert!(matches!(Photo::new(large), Err(PhotoError::TooLarge(_))));
}

#[test]
fn prices_are_read_to_the_ore() {
    for (text, ore) in [
        ("21,90", 2190),
        ("-5", -500),
        ("−0,5", -50),
        ("1.05", 105),
        ("1 234,50", 123_450),
        ("- 1\u{a0}234,50", -123_450),
    ] {
        assert_eq!(text.parse(), Ok(Ore(ore)), "{text}");
    }
    for text in ["", "-", "1,234", "1 kr", "--1", "+1"] {
        assert!(text.parse::<Ore>().is_err(), "{text}");
    }
    assert_eq!(Ore(-50).to_string(), "-0,50");
}
