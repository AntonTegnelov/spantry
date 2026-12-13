//! The `spantry` command-line interface.

use std::path::PathBuf;
use std::process::ExitCode;

use chrono::{Local, NaiveDate};
use clap::{Parser, Subcommand, ValueEnum};
use spantry_domain::conversion::Conversion;
use spantry_domain::expiry::Location;
use spantry_domain::inventory::{
    AddItem, Category, Clock, Consumed, Inventory, Item, ItemId, ItemView, ProductName, ShelfLife,
};
use spantry_domain::quantity::Quantity;
use spantry_sqlite::SqliteStore;

/// Track the food at home and when it expires.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// The database file. Defaults to spantry/spantry.db in the XDG data directory.
    #[arg(long, env = "SPANTRY_DB", global = true)]
    db: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Store a new item.
    Add {
        /// What it is, such as "mjölk".
        product: String,
        /// How much, such as "1,5 l", "500 g" or "12 st".
        quantity: Quantity,
        /// Needed the first time a product is stored, such as "dairy".
        #[arg(long, short)]
        category: Option<String>,
        /// Where it is kept.
        #[arg(long = "in", default_value = "fridge")]
        location: Location,
        /// The best-before date printed on the pack, as YYYY-MM-DD.
        #[arg(long, short)]
        best_before: Option<NaiveDate>,
    },
    /// List everything, soonest expiry first.
    List,
    /// Mark an item as opened today.
    Open { id: i64 },
    /// Move an item to another place.
    Move { id: i64, location: Location },
    /// Use or eat some of an item, or all of it when no quantity is given.
    Eat { id: i64, quantity: Option<Quantity> },
    /// Throw an item away.
    Discard { id: i64 },
    /// Show or change how long each category keeps.
    #[command(subcommand)]
    ShelfLife(ShelfLifeCommand),
    /// Show or set how a product's amounts convert between weight, volume and pieces.
    #[command(subcommand)]
    Conversion(ConversionCommand),
}

#[derive(Subcommand)]
enum ConversionCommand {
    /// Show every known conversion.
    List,
    /// Record that one amount of a product is as much as another, such as
    /// `conversion set ägg "1 st" "60 g"`.
    Set {
        product: String,
        from: Quantity,
        to: Quantity,
    },
}

#[derive(Subcommand)]
enum ShelfLifeCommand {
    /// Show the shelf-life table.
    List,
    /// Set how many days a category keeps in one place and state.
    Set {
        category: String,
        location: Location,
        state: State,
        days: u32,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum State {
    Unopened,
    Opened,
}

struct SystemClock;

impl Clock for SystemClock {
    fn today(&self) -> NaiveDate {
        Local::now().date_naive()
    }
}

/// A failure the user can act on, reported on stderr with a non-zero exit.
#[derive(Debug)]
struct Failure(String);

impl<E: std::error::Error> From<E> for Failure {
    fn from(error: E) -> Self {
        Failure(error.to_string())
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(output) => {
            print!("{output}");
            ExitCode::SUCCESS
        }
        Err(Failure(message)) => {
            eprintln!("spantry: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<String, Failure> {
    let path = match cli.db {
        Some(path) => path,
        None => default_database()?,
    };
    if let Some(directory) = path.parent() {
        std::fs::create_dir_all(directory)?;
    }
    let inventory = Inventory::new(SqliteStore::open(&path)?, SystemClock);
    execute(&inventory, cli.command)
}

fn default_database() -> Result<PathBuf, Failure> {
    let data = match std::env::var_os("XDG_DATA_HOME") {
        Some(data) => PathBuf::from(data),
        None => std::env::var_os("HOME")
            .map(|home| PathBuf::from(home).join(".local/share"))
            .ok_or_else(|| {
                Failure("neither XDG_DATA_HOME nor HOME is set; pass --db".to_owned())
            })?,
    };
    Ok(data.join("spantry/spantry.db"))
}

fn execute(
    inventory: &Inventory<SqliteStore, SystemClock>,
    command: Command,
) -> Result<String, Failure> {
    Ok(match command {
        Command::Add {
            product,
            quantity,
            category,
            location,
            best_before,
        } => {
            let view = inventory.add(AddItem {
                product: ProductName::new(&product)?,
                category: category.as_deref().map(Category::new).transpose()?,
                quantity,
                location,
                printed_best_before: best_before,
            })?;
            format!("Added {}\n", describe(&view))
        }
        Command::List => render_list(&inventory.list()?),
        Command::Open { id } => format!("Opened {}\n", describe(&inventory.open(ItemId(id))?)),
        Command::Move { id, location } => {
            format!(
                "Moved {}\n",
                describe(&inventory.move_to(ItemId(id), location)?)
            )
        }
        Command::Eat { id, quantity } => match inventory.consume(ItemId(id), quantity)? {
            Consumed::Remaining(view) => format!("Left: {}\n", describe(&view)),
            Consumed::Finished(item) => format!("Finished {}\n", name(&item)),
        },
        Command::Discard { id } => format!("Discarded {}\n", name(&inventory.discard(ItemId(id))?)),
        Command::ShelfLife(ShelfLifeCommand::List) => render_shelf_lives(&inventory.shelf_lives()?),
        Command::ShelfLife(ShelfLifeCommand::Set {
            category,
            location,
            state,
            days,
        }) => {
            let shelf_life = ShelfLife {
                category: Category::new(&category)?,
                location,
                opened: matches!(state, State::Opened),
                days,
            };
            inventory.set_shelf_life(&shelf_life)?;
            format!(
                "{category} keeps {days} days {} in the {location}\n",
                state_name(shelf_life.opened)
            )
        }
        Command::Conversion(ConversionCommand::List) => {
            render_conversions(&inventory.conversions()?)
        }
        Command::Conversion(ConversionCommand::Set { product, from, to }) => {
            let product = ProductName::new(&product)?;
            inventory.set_conversion(&product, Conversion::new(from, to)?)?;
            format!("{from} {product} is {to}\n")
        }
    })
}

fn name(item: &Item) -> String {
    format!("#{} {} ({})", item.id, item.product, item.quantity)
}

fn describe(view: &ItemView) -> String {
    format!(
        "{} in the {}, {}",
        name(&view.item),
        view.item.facts.location,
        expiry_text(view)
    )
}

fn expiry_text(view: &ItemView) -> String {
    match view.days_left {
        days if days < 0 => format!("expired {} ({} days ago)", view.expires_on, -days),
        0 => format!("expires {} (today)", view.expires_on),
        1 => format!("expires {} (tomorrow)", view.expires_on),
        days => format!("expires {} (in {days} days)", view.expires_on),
    }
}

fn state_name(opened: bool) -> &'static str {
    if opened { "opened" } else { "unopened" }
}

fn render_list(views: &[ItemView]) -> String {
    if views.is_empty() {
        return "Nothing stored.\n".to_owned();
    }
    let rows: Vec<[String; 6]> = views
        .iter()
        .map(|view| {
            [
                view.item.id.to_string(),
                view.item.product.to_string(),
                view.item.quantity.to_string(),
                view.item.facts.location.to_string(),
                state_name(view.item.facts.is_opened()).to_owned(),
                expiry_text(view),
            ]
        })
        .collect();
    table(
        ["id", "product", "quantity", "where", "state", "expiry"],
        &rows,
    )
}

fn render_conversions(rows: &[(ProductName, Conversion)]) -> String {
    if rows.is_empty() {
        return "No conversions.\n".to_owned();
    }
    let rows: Vec<[String; 3]> = rows
        .iter()
        .map(|(product, conversion)| {
            [
                product.to_string(),
                conversion.from().to_string(),
                conversion.to().to_string(),
            ]
        })
        .collect();
    table(["product", "amount", "is"], &rows)
}

fn render_shelf_lives(rows: &[ShelfLife]) -> String {
    let rows: Vec<[String; 4]> = rows
        .iter()
        .map(|row| {
            [
                row.category.to_string(),
                row.location.to_string(),
                state_name(row.opened).to_owned(),
                row.days.to_string(),
            ]
        })
        .collect();
    table(["category", "where", "state", "days"], &rows)
}

/// Left-aligned columns separated by two spaces.
fn table<const N: usize>(header: [&str; N], rows: &[[String; N]]) -> String {
    let mut widths = header.map(|title| title.chars().count());
    for row in rows {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = (*width).max(cell.chars().count());
        }
    }
    let line = |cells: Vec<&str>| {
        let padded: Vec<String> = cells
            .iter()
            .zip(widths)
            .map(|(cell, width)| format!("{cell:<width$}"))
            .collect();
        format!("{}\n", padded.join("  ").trim_end())
    };
    let mut output = line(header.to_vec());
    for row in rows {
        output.push_str(&line(row.iter().map(String::as_str).collect()));
    }
    output
}
