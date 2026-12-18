//! Commands for the food in store: items, shelf lives and conversions.

use std::fmt::Write;

use chrono::NaiveDate;
use clap::{Subcommand, ValueEnum};
use spantry_domain::conversion::Conversion;
use spantry_domain::expiry::Location;
use spantry_domain::inventory::{
    AddItem, Category, Clock, Consumed, Inventory, Item, ItemId, ItemView, ProductName, ShelfLife,
    Store,
};
use spantry_domain::quantity::Quantity;

use crate::Failure;
use crate::render::table;

#[derive(Subcommand)]
pub enum InventoryCommand {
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
        #[arg(long = "in", default_value_t = Location::default())]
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
    /// Eat or use some of a product, one portion when no quantity is given,
    /// soonest expiry first.
    Ate {
        product: String,
        quantity: Option<Quantity>,
    },
    /// Take the soonest-expiring whole item of a product out of storage.
    TookOut {
        product: String,
        /// Where it was taken from.
        #[arg(long)]
        from: Option<Location>,
    },
    /// Show or change how long each category keeps.
    #[command(subcommand)]
    ShelfLife(ShelfLifeCommand),
    /// Show or set how a product's amounts convert between weight, volume and pieces.
    #[command(subcommand)]
    Conversion(ConversionCommand),
}

#[derive(Subcommand)]
pub enum ConversionCommand {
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
pub enum ShelfLifeCommand {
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
pub enum State {
    Unopened,
    Opened,
}

pub fn execute<S: Store, C: Clock>(
    inventory: &Inventory<S, C>,
    command: InventoryCommand,
) -> Result<String, Failure> {
    Ok(match command {
        InventoryCommand::Add {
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
        InventoryCommand::List => render_list(&inventory.list()?),
        InventoryCommand::Open { id } => {
            format!("Opened {}\n", describe(&inventory.open(ItemId(id))?))
        }
        InventoryCommand::Move { id, location } => {
            format!(
                "Moved {}\n",
                describe(&inventory.move_to(ItemId(id), location)?)
            )
        }
        InventoryCommand::Eat { id, quantity } => match inventory.consume(ItemId(id), quantity)? {
            Consumed::Remaining(view) => format!("Left: {}\n", describe(&view)),
            Consumed::Finished(item) => format!("Finished {}\n", name(&item)),
        },
        InventoryCommand::Discard { id } => {
            format!("Discarded {}\n", name(&inventory.discard(ItemId(id))?))
        }
        InventoryCommand::Ate { product, quantity } => {
            let product = ProductName::new(&product)?;
            let left = inventory.eat_product(&product, quantity)?;
            if left.is_empty() {
                format!("No {product} left\n")
            } else {
                let mut output = String::new();
                for view in &left {
                    writeln!(output, "Left: {}", describe(view))
                        .expect("writing to a String cannot fail");
                }
                output
            }
        }
        InventoryCommand::TookOut { product, from } => {
            let item = inventory.take_out(&ProductName::new(&product)?, from)?;
            format!(
                "Took out {} from the {}\n",
                name(&item),
                item.facts.location
            )
        }
        InventoryCommand::ShelfLife(ShelfLifeCommand::List) => {
            render_shelf_lives(&inventory.shelf_lives()?)
        }
        InventoryCommand::ShelfLife(ShelfLifeCommand::Set {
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
        InventoryCommand::Conversion(ConversionCommand::List) => {
            render_conversions(&inventory.conversions()?)
        }
        InventoryCommand::Conversion(ConversionCommand::Set { product, from, to }) => {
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
