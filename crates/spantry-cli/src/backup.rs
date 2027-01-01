//! Dated copies of the database, of which the newest are kept.

use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use clap::Args;
use spantry_sqlite::SqliteStore;

use crate::Failure;

/// Copy the database into a directory, also while it is being served.
#[derive(Args)]
pub struct BackupArgs {
    directory: PathBuf,
    /// How many copies to keep; the oldest beyond that are deleted.
    #[arg(long, default_value_t = 30, value_parser = clap::value_parser!(u32).range(1..))]
    keep: u32,
}

pub fn execute(
    store: &SqliteStore,
    today: NaiveDate,
    args: &BackupArgs,
) -> Result<String, Failure> {
    std::fs::create_dir_all(&args.directory)?;
    let copy = args.directory.join(format!("spantry-{today}.db"));
    store.copy_to(&copy)?;
    let mut copies = dated_copies(&args.directory)?;
    copies.sort();
    let excess = copies.len().saturating_sub(usize::try_from(args.keep)?);
    for old in &copies[..excess] {
        std::fs::remove_file(old)?;
    }
    Ok(format!("Backed up to {}\n", copy.display()))
}

/// The files in `directory` that this command made. Their names sort by date.
fn dated_copies(directory: &Path) -> Result<Vec<PathBuf>, Failure> {
    let mut copies = Vec::new();
    for entry in std::fs::read_dir(directory)? {
        let path = entry?.path();
        let is_copy = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_prefix("spantry-")?.strip_suffix(".db"))
            .is_some_and(|date| date.parse::<NaiveDate>().is_ok());
        if is_copy {
            copies.push(path);
        }
    }
    Ok(copies)
}
