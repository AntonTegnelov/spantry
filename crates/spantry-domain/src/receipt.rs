//! Taking purchases in from photos of receipts.
//!
//! Food that Spantry recognises goes straight into the inventory. A line it
//! does not recognise waits until the owner says what it is, once: the next
//! receipt with the same printed text is recognised.

mod intake;
mod ore;
mod photo;
mod reading;
mod record;

pub use intake::{Answer, Lender, ReceiptError, Receipts, TakenIn, take_in};
pub use ore::{Ore, OreError};
pub use photo::{Photo, PhotoError, PhotoFormat, PhotoHash};
pub use reading::{Care, Food, ReadLine, ReaderError, Reading, ReceiptReader, Vocabulary};
pub use record::{
    Entry, Line, LineId, LineState, Meaning, NewReceipt, Printed, Receipt, ReceiptId, ReceiptStore,
};
