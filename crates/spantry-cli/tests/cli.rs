use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A database file of its own for one test, removed when the test ends. What a
/// killed run left is removed first.
struct Database(PathBuf);

impl Database {
    fn new(test: &str) -> Self {
        let directory = std::env::temp_dir().join("spantry-tests").join(test);
        let _ = std::fs::remove_dir_all(&directory);
        Database(directory.join("spantry.db"))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Database {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
    }
}

fn spantry(database: &Database, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_spantry"))
        .arg("--db")
        .arg(database.path())
        .args(args)
        .output()
        .unwrap()
}

fn stdout(output: &Output) -> String {
    assert!(
        output.status.success(),
        "failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout.clone()).unwrap()
}

#[test]
fn an_added_item_shows_up_in_the_list_and_disappears_when_eaten_up() {
    let database = Database::new("flow");

    let added = stdout(&spantry(
        &database,
        &["add", "Mjölk", "1,5 l", "-c", "dairy", "-b", "2099-01-01"],
    ));
    let listed = stdout(&spantry(&database, &["list"]));
    let eaten = stdout(&spantry(&database, &["eat", "1", "2 dl"]));
    let finished = stdout(&spantry(&database, &["eat", "1"]));
    let empty = stdout(&spantry(&database, &["list"]));

    assert!(
        added.starts_with("Added #1 mjölk (1,5 l) in the fridge, expires 2099-01-01 (in "),
        "{added}"
    );
    assert!(
        listed
            .lines()
            .nth(1)
            .unwrap()
            .starts_with("1   mjölk    1,5 l     fridge  unopened"),
        "{listed}"
    );
    assert!(
        eaten.starts_with("Left: #1 mjölk (1,3 l) in the fridge"),
        "{eaten}"
    );
    assert_eq!(finished, "Finished #1 mjölk (1,3 l)\n");
    assert_eq!(empty, "Nothing stored.\n");
}

#[test]
fn a_refused_command_explains_why_on_stderr_and_exits_non_zero() {
    let database = Database::new("refused");

    let output = spantry(&database, &["eat", "7"]);

    assert!(!output.status.success());
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "spantry: no item with id 7\n"
    );
}

#[test]
fn input_that_does_not_parse_is_rejected_before_anything_is_stored() {
    let database = Database::new("parse");

    let bad_unit = spantry(&database, &["add", "mjölk", "2 cups", "-c", "dairy"]);
    let bad_place = spantry(
        &database,
        &["add", "mjölk", "1 l", "-c", "dairy", "--in", "garage"],
    );

    assert!(!bad_unit.status.success());
    assert!(!bad_place.status.success());
    assert_eq!(stdout(&spantry(&database, &["list"])), "Nothing stored.\n");
}

#[test]
fn a_changed_shelf_life_is_shown_in_the_table() {
    let database = Database::new("shelf-life");

    let set = stdout(&spantry(
        &database,
        &["shelf-life", "set", "dairy", "kyl", "opened", "4"],
    ));
    let table = stdout(&spantry(&database, &["shelf-life", "list"]));

    assert_eq!(set, "dairy keeps 4 days opened in the fridge\n");
    assert!(
        table.lines().any(|line| line
            .split_whitespace()
            .eq(["dairy", "fridge", "opened", "4"])),
        "{table}"
    );
}

#[test]
fn a_conversion_lets_an_item_counted_in_pieces_be_eaten_by_weight() {
    let database = Database::new("conversion");
    stdout(&spantry(&database, &["add", "ägg", "12 st", "-c", "eggs"]));

    let set = stdout(&spantry(
        &database,
        &["conversion", "set", "ägg", "1 st", "60 g"],
    ));
    let eaten = stdout(&spantry(&database, &["eat", "1", "120 g"]));

    assert_eq!(set, "1 st ägg is 60 g\n");
    assert!(eaten.starts_with("Left: #1 ägg (10 st)"), "{eaten}");
}

#[test]
fn a_recipe_is_added_shown_and_put_into_the_rotation() {
    let database = Database::new("recipe");

    let added = stdout(&spantry(
        &database,
        &[
            "recipe",
            "add",
            "Chili",
            "-p",
            "6",
            "-t",
            "matlåda",
            "-i",
            "500 g köttfärs",
            "-i",
            "½ tsk salt",
        ],
    ));
    let rotation = stdout(&spantry(&database, &["rotation", "add", "chili"]));
    let listed = stdout(&spantry(&database, &["rotation", "list"]));

    assert_eq!(
        added,
        "Added chili (6 portions; batch)\n  500 g köttfärs\n  2,5 ml salt\n"
    );
    assert_eq!(rotation, "chili is in the rotation\n");
    assert_eq!(listed, "dish   last cooked\nchili  never\n");
}

#[test]
fn a_recipe_without_ingredients_is_refused_by_the_command_line() {
    let database = Database::new("recipe-refused");

    let output = spantry(
        &database,
        &["recipe", "add", "Chili", "-p", "6", "-t", "batch"],
    );

    assert!(!output.status.success());
    assert_eq!(
        stdout(&spantry(&database, &["recipe", "list"])),
        "No recipes.\n"
    );
}

#[test]
fn cooking_takes_ingredients_and_a_plan_counts_the_portions_in_stock() {
    let database = Database::new("kitchen");
    stdout(&spantry(
        &database,
        &["add", "köttfärs", "500 g", "-c", "meat"],
    ));
    stdout(&spantry(
        &database,
        &[
            "recipe",
            "add",
            "chili",
            "-p",
            "6",
            "-t",
            "batch",
            "-i",
            "500 g köttfärs",
            "-i",
            "1 tsk salt",
        ],
    ));
    stdout(&spantry(&database, &["rotation", "add", "chili"]));

    let cooked = stdout(&spantry(&database, &["cook", "chili", "--freeze", "4"]));
    let plan = stdout(&spantry(
        &database,
        &["plan", "new", "--portions", "10", "--start", "2026-12-14"],
    ));

    assert!(
        cooked.starts_with("Cooked chili (6 portions)\n"),
        "{cooked}"
    );
    assert!(
        cooked.ends_with("Not taken from stock:\n  5 ml salt (not in stock)\n"),
        "{cooked}"
    );
    assert!(
        plan.starts_with("10 portions over 7 days from 2026-12-14\nFrom stock: 6 portions\n"),
        "{plan}"
    );
    assert!(plan.contains("chili  2026-12-14  1"), "{plan}");
}

#[test]
fn the_shopping_list_groups_what_the_plan_still_needs() {
    let database = Database::new("shop");
    stdout(&spantry(
        &database,
        &["add", "köttfärs", "200 g", "-c", "meat", "-b", "2099-01-01"],
    ));
    stdout(&spantry(
        &database,
        &[
            "recipe",
            "add",
            "chili",
            "-p",
            "6",
            "-t",
            "batch",
            "-i",
            "500 g köttfärs",
            "-i",
            "1 tsk spiskummin",
        ],
    ));
    stdout(&spantry(&database, &["rotation", "add", "chili"]));
    stdout(&spantry(&database, &["plan", "new", "--portions", "6"]));

    let list = stdout(&spantry(&database, &["shop"]));

    assert_eq!(
        list,
        "meat\n  300 g köttfärs\n(no category)\n  5 ml spiskummin\n"
    );
}

#[test]
fn a_refusal_the_user_can_fix_says_which_command_fixes_it() {
    let database = Database::new("hints");

    let shop = spantry(&database, &["shop"]);
    let plan = spantry(&database, &["plan", "new", "--portions", "4"]);
    let add = spantry(&database, &["add", "ost", "1 st", "-c", "dry goods"]);

    assert!(
        String::from_utf8_lossy(&shop.stderr).contains("`spantry plan new --portions N`"),
        "{shop:?}"
    );
    assert!(
        String::from_utf8_lossy(&plan.stderr).contains("`spantry rotation add`"),
        "{plan:?}"
    );
    assert!(
        String::from_utf8_lossy(&add.stderr).contains("`spantry shelf-life set`"),
        "{add:?}"
    );
}

#[test]
fn eating_and_taking_out_by_name_works_on_the_soonest_expiring_item() {
    let database = Database::new("by-name");
    stdout(&spantry(
        &database,
        &["add", "chili", "3 st", "-c", "cooked"],
    ));
    stdout(&spantry(
        &database,
        &["add", "smör", "500 g", "-c", "dairy", "--in", "freezer"],
    ));

    let ate = stdout(&spantry(&database, &["ate", "chili"]));
    let took = stdout(&spantry(
        &database,
        &["took-out", "smör", "--from", "freezer"],
    ));

    assert!(
        ate.starts_with("Left: #1 chili (2 st) in the fridge"),
        "{ate}"
    );
    assert_eq!(took, "Took out #2 smör (500 g) from the freezer\n");
}

#[test]
fn cooking_says_what_is_left_over_and_where_it_is_used() {
    let database = Database::new("byproduct");
    let add = |name: &str, ingredient: &str, byproduct: &[&str]| {
        let recipe = [
            "recipe", "add", name, "-p", "2", "-t", "solo", "-i", ingredient,
        ];
        stdout(&spantry(&database, &[&recipe, byproduct].concat()))
    };
    let added = add(
        "bacon",
        "140 g sidfläsk",
        &["-b", "½ dl baconfett (condiments)"],
    );
    add("stekt potatis", "1 msk baconfett", &[]);

    let cooked = stdout(&spantry(&database, &["cook", "bacon"]));

    assert!(
        added.ends_with("Leaves behind:\n  50 ml baconfett (condiments)\n"),
        "{added}"
    );
    assert!(
        cooked.contains("Left over:\n  #2 50 ml baconfett in the fridge, expires "),
        "{cooked}"
    );
    assert!(cooked.contains("; use it in stekt potatis\n"), "{cooked}");
}

#[test]
fn adding_a_client_prints_only_its_key() {
    let database = Database::new("client");

    let key = stdout(&spantry(&database, &["client", "add", "Claude", "--agent"]));
    let listed = stdout(&spantry(&database, &["client", "list"]));
    stdout(&spantry(&database, &["client", "remove", "claude"]));
    let left = stdout(&spantry(&database, &["client", "list"]));

    assert_eq!(key.trim_end().len(), "spantry_".len() + 64, "{key}");
    assert!(key.starts_with("spantry_"), "{key}");
    assert!(listed.contains("claude  agent"), "{listed}");
    assert_eq!(left, "No client can call the API yet.\n");
}

#[test]
fn a_backup_holds_the_data_and_the_oldest_beyond_the_limit_goes() {
    let database = Database::new("backup");
    stdout(&spantry(&database, &["add", "mjölk", "1 l", "-c", "dairy"]));
    let directory = database.path().parent().unwrap().join("backups");
    std::fs::create_dir_all(&directory).unwrap();
    for name in ["spantry-2001-01-01.db", "spantry-2001-01-02.db", "notes.db"] {
        std::fs::write(directory.join(name), "").unwrap();
    }

    let path = directory.to_str().unwrap();
    let said = stdout(&spantry(&database, &["backup", path, "--keep", "2"]));

    let copy = Path::new(said.trim_end().strip_prefix("Backed up to ").unwrap());
    let restored = Command::new(env!("CARGO_BIN_EXE_spantry"))
        .args(["--db", copy.to_str().unwrap(), "list"])
        .output()
        .unwrap();
    assert!(stdout(&restored).contains("mjölk"));
    assert!(!directory.join("spantry-2001-01-01.db").exists());
    assert!(directory.join("spantry-2001-01-02.db").exists());
    assert!(directory.join("notes.db").exists());
}

#[test]
fn a_receipt_needs_a_key_to_be_read() {
    let database = Database::new("receipt");
    let photo = database.path().with_file_name("receipt.jpg");
    stdout(&spantry(&database, &["list"]));
    std::fs::write(&photo, [0xff, 0xd8, 0xff]).unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_spantry"))
        .env_remove("ANTHROPIC_API_KEY")
        .args(["--db", database.path().to_str().unwrap()])
        .args(["receipt", "read", photo.to_str().unwrap()])
        .output()
        .unwrap();
    let waiting = stdout(&spantry(&database, &["receipt", "waiting"]));

    assert!(!output.status.success());
    let message = String::from_utf8(output.stderr).unwrap();
    assert!(message.contains("set ANTHROPIC_API_KEY"), "{message}");
    assert_eq!(waiting, "No receipt line waits for you.\n");
}
