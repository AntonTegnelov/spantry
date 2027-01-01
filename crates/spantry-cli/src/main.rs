//! The `spantry` command-line interface.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;

mod inventory;
mod kitchen;
mod recipes;
mod render;

use chrono::{Local, NaiveDate};
use clap::{Parser, Subcommand};
use spantry_domain::inventory::{Clock, Inventory};
use spantry_domain::kitchen::Kitchen;
use spantry_domain::recipe::Cookbook;
use spantry_sqlite::SqliteStore;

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
    /// Serve the same capabilities as a JSON API over HTTP.
    Serve {
        /// The address to listen on. Use 0.0.0.0:7878 to accept connections
        /// from other machines; the API has no authentication of its own.
        #[arg(long, default_value = "127.0.0.1:7878")]
        listen: SocketAddr,
    },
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
        _ => None,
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
        Command::Serve { listen } => serve(listen, store),
        Command::Plan(command) => kitchen::execute_plan(
            &Kitchen::new(&store, SystemClock),
            SystemClock.today(),
            &command,
        ),
    }
}

fn serve(listen: SocketAddr, store: SqliteStore) -> Result<String, Failure> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let listener = tokio::net::TcpListener::bind(listen).await?;
        spantry_http::serve(listener, store, SystemClock).await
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
