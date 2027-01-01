//! Commands for taking groceries in from receipts.

use std::path::PathBuf;

use clap::{Args, Subcommand};
use spantry_domain::expiry::Location;
use spantry_domain::inventory::{Category, Clock, ProductName, Store};
use spantry_domain::quantity::Quantity;
use spantry_domain::receipt::{
    Answer, Lender, Line, LineId, Photo, Receipt, ReceiptId, ReceiptReader, ReceiptStore, Receipts,
    take_in,
};

use crate::Failure;
use crate::render::table;

#[derive(Subcommand)]
pub enum ReceiptCommand {
    /// Read a photo of a receipt and store the food on it. Needs
    /// `ANTHROPIC_API_KEY`.
    Read { photo: PathBuf },
    /// List the lines that wait for you to say what they are.
    Waiting,
    /// Show a receipt with all its lines.
    Show { id: i64 },
    /// Store the food on a line, and do so by itself the next time. What you
    /// leave out is taken from the suggestion.
    Accept(AcceptArgs),
    /// Leave a line out, now and the next time.
    Skip { line: i64 },
}

#[derive(Args)]
pub struct AcceptArgs {
    line: i64,
    #[arg(long, short)]
    product: Option<String>,
    #[arg(long, short)]
    category: Option<String>,
    /// How much was bought in all, such as "1,5 l".
    #[arg(long, short)]
    quantity: Option<Quantity>,
    /// Where it is kept: fridge, freezer or pantry.
    #[arg(long = "in", short)]
    location: Option<Location>,
}

/// A store that nothing else in this process uses.
struct Sole<'a, S>(&'a S);

impl<S: Store + ReceiptStore> Lender for Sole<'_, S> {
    type Store = S;

    fn lend<T>(&self, work: impl FnOnce(&S) -> T) -> T {
        work(self.0)
    }
}

pub fn execute<S: Store + ReceiptStore>(
    store: &S,
    clock: &impl Clock,
    reader: &impl ReceiptReader,
    command: ReceiptCommand,
) -> Result<String, Failure> {
    let receipts = Receipts::new(store, clock);
    Ok(match command {
        ReceiptCommand::Read { photo } => {
            let photo = Photo::new(std::fs::read(photo)?)?;
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;
            let taken_in = runtime.block_on(take_in(&Sole(store), clock, reader, &photo))?;
            let note = if taken_in.known {
                "This receipt was taken in before; nothing changed.\n"
            } else {
                ""
            };
            format!("{note}{}", render(&taken_in.receipt))
        }
        ReceiptCommand::Waiting => {
            let lines = receipts.waiting()?;
            if lines.is_empty() {
                "No receipt line waits for you.\n".to_owned()
            } else {
                lines_table(&lines)
            }
        }
        ReceiptCommand::Show { id } => render(&receipts.receipt(ReceiptId(id))?),
        ReceiptCommand::Accept(args) => lines_table(&receipts.accept(
            LineId(args.line),
            Answer {
                product: args.product.as_deref().map(ProductName::new).transpose()?,
                category: args.category.as_deref().map(Category::new).transpose()?,
                quantity: args.quantity,
                location: args.location,
            },
        )?),
        ReceiptCommand::Skip { line } => lines_table(&receipts.skip(LineId(line))?),
    })
}

fn render(receipt: &Receipt) -> String {
    let shop = receipt.shop.as_deref().unwrap_or("unknown shop");
    let when = receipt
        .bought_at
        .map_or_else(String::new, |at| at.format(", %Y-%m-%d %H:%M").to_string());
    let warning = if receipt.adds_up {
        ""
    } else {
        "The lines do not sum to the total, so something was misread and all food waits.\n"
    };
    format!(
        "Receipt {}: {shop}{when}, {} kr\n{warning}{}",
        receipt.id,
        receipt.total,
        lines_table(&receipt.lines)
    )
}

fn lines_table(lines: &[Line]) -> String {
    let or_unknown = |text: Option<String>| text.unwrap_or_else(|| "?".to_owned());
    let rows: Vec<[String; 8]> = lines
        .iter()
        .map(|line| {
            let entry = &line.entry;
            let food = entry.product.is_some();
            let cell = |text: Option<String>| {
                if food {
                    or_unknown(text)
                } else {
                    String::new()
                }
            };
            [
                line.id.to_string(),
                entry.printed.to_string(),
                entry.price.to_string(),
                entry.state.name().to_owned(),
                cell(entry.product.as_ref().map(ToString::to_string)),
                cell(entry.category.as_ref().map(ToString::to_string)),
                cell(entry.quantity.map(|quantity| quantity.to_string())),
                cell(entry.location.map(|place| place.to_string())),
            ]
        })
        .collect();
    table(
        [
            "line", "printed", "price", "state", "product", "category", "quantity", "where",
        ],
        &rows,
    )
}
