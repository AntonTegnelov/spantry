//! The `spantry` command-line interface.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;

mod backup;
mod clients;
mod inventory;
mod kitchen;
mod receipts;
mod recipes;
mod render;

use chrono::{Local, NaiveDate};
use clap::{Parser, Subcommand};
use spantry_claude::ClaudeReader;
use spantry_domain::access::Clients;
use spantry_domain::inventory::{Clock, Inventory};
use spantry_domain::kitchen::Kitchen;
use spantry_domain::recipe::Cookbook;
use spantry_sqlite::SqliteStore;
use tracing::Level;
use tracing_subscriber::filter::Targets;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// Track the food at home, its expiry, and the recipes it goes into.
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
    #[command(flatten)]
    Inventory(inventory::InventoryCommand),
    /// Add, show and remove recipes.
    #[command(subcommand)]
    Recipe(recipes::RecipeCommand),
    /// The batch dishes in regular use.
    #[command(subcommand)]
    Rotation(recipes::RotationCommand),
    /// Record that a dish was cooked today: takes its ingredients from stock
    /// and stores the portions.
    Cook(kitchen::CookArgs),
    /// Plan which batch dishes to cook for the coming days.
    #[command(subcommand)]
    Plan(kitchen::PlanCommand),
    /// What to buy so the current plan can be cooked.
    Shop,
    /// Take groceries in from photos of receipts.
    #[command(subcommand)]
    Receipt(receipts::ReceiptCommand),
    /// Serve the same capabilities as a JSON API over HTTP.
    Serve {
        /// The address to listen on. The API is plain HTTP, so put something
        /// that adds TLS in front of it before other machines use it.
        #[arg(long, default_value = "127.0.0.1:7878")]
        listen: SocketAddr,
    },
    /// The programs that may call the API, each with a key of its own.
    #[command(subcommand)]
    Client(clients::ClientCommand),
    Backup(backup::BackupArgs),
}

struct SystemClock;

impl Clock for SystemClock {
    fn today(&self) -> NaiveDate {
        Local::now().date_naive()
    }
}

/// A failure the user can act on, reported on stderr with a non-zero exit.
#[derive(Debug)]
pub struct Failure(String);

impl<E: std::error::Error + 'static> From<E> for Failure {
    fn from(error: E) -> Self {
        match hint(&error) {
            Some(command) => Failure(format!("{error}; {command}")),
            None => Failure(error.to_string()),
        }
    }
}

/// The command that fixes a refusal, for the refusals the user fixes by
/// running one.
fn hint(error: &(dyn std::error::Error + 'static)) -> Option<&'static str> {
    use spantry_domain::inventory::InventoryError;
    use spantry_domain::kitchen::KitchenError;
    use spantry_domain::receipt::{ReaderError, ReceiptError};
    use spantry_domain::recipe::RecipeError;

    let inventory = match error.downcast_ref::<KitchenError>() {
        Some(KitchenError::NoPlan) => return Some("make one with `spantry plan new --portions N`"),
        Some(KitchenError::EmptyRotation) => {
            return Some("add a dish with `spantry rotation add`");
        }
        Some(KitchenError::Inventory(inventory)) => Some(inventory),
        _ => match error.downcast_ref::<RecipeError>() {
            Some(RecipeError::Inventory(inventory)) => Some(inventory),
            _ => error.downcast_ref::<InventoryError>(),
        },
    };
    match inventory {
        Some(InventoryError::MissingShelfLife { .. }) => {
            Some("add one with `spantry shelf-life set`")
        }
        _ => error
            .downcast_ref::<ReceiptError>()
            .filter(|error| matches!(error, ReceiptError::Reader(ReaderError::NotSetUp)))
            .map(|_| "set ANTHROPIC_API_KEY"),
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
    let store = SqliteStore::open(&path)?;
    match cli.command {
        Command::Inventory(command) => {
            inventory::execute(&Inventory::new(&store, SystemClock), command)
        }
        Command::Recipe(command) => recipes::execute_recipe(&Cookbook::new(&store), command),
        Command::Rotation(command) => recipes::execute_rotation(
            &Cookbook::new(&store),
            &Kitchen::new(&store, SystemClock),
            command,
        ),
        Command::Cook(args) => kitchen::execute_cook(&Kitchen::new(&store, SystemClock), &args),
        Command::Shop => kitchen::execute_shop(&Kitchen::new(&store, SystemClock)),
        Command::Receipt(command) => {
            receipts::execute(&store, &SystemClock, &receipt_reader()?, command)
        }
        Command::Client(command) => clients::execute(&Clients::new(&store), &SystemClock, command),
        Command::Backup(args) => backup::execute(&store, SystemClock.today(), &args),
        Command::Serve { listen } => serve(listen, store),
        Command::Plan(command) => kitchen::execute_plan(
            &Kitchen::new(&store, SystemClock),
            SystemClock.today(),
            &command,
        ),
    }
}

/// The receipt reader, when there is a key for it.
fn receipt_reader() -> Result<Option<ClaudeReader>, Failure> {
    match std::env::var("ANTHROPIC_API_KEY") {
        Ok(key) if !key.is_empty() => Ok(Some(ClaudeReader::new(&key)?)),
        _ => Ok(None),
    }
}

fn serve(listen: SocketAddr, store: SqliteStore) -> Result<String, Failure> {
    // The MCP library logs the start and end of every request.
    let levels = Targets::new()
        .with_default(Level::INFO)
        .with_target("rmcp", Level::WARN);
    tracing_subscriber::registry()
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
        .with(levels)
        .init();
    let reader = receipt_reader()?;
    if reader.is_none() {
        tracing::warn!("ANTHROPIC_API_KEY is not set, so photos of receipts are refused");
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let listener = tokio::net::TcpListener::bind(listen).await?;
        spantry_http::serve(listener, store, SystemClock, reader).await
    })?;
    Ok(String::new())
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
