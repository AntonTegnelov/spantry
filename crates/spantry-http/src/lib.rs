//! Spantry over HTTP: a JSON API with the same capabilities as the CLI.
//!
//! Requests take amounts, places and dates in the same text forms the CLI
//! accepts ("500 g", "fridge", "2026-12-24"), and responses render them the
//! same way.
//!
//! Every request needs the key of a client; `/health` is the exception.
//!
//! `/mcp` offers a part of it to agents over the Model Context Protocol.

mod error;
mod gate;
mod json;
mod mcp;
mod receipts;
mod routes;

use std::sync::{Arc, Mutex, MutexGuard};

use axum::Router;
use spantry_domain::access::ClientStore;
use spantry_domain::inventory::{Clock, Store};
use spantry_domain::kitchen::PlanStore;
use spantry_domain::receipt::{Lender, ReceiptReader, ReceiptStore};
use spantry_domain::recipe::RecipeStore;
use tokio::signal::unix::{SignalKind, signal};

pub use error::ApiError;

/// Everything the API needs from its store.
pub trait Backend:
    Store + RecipeStore + PlanStore + ClientStore + ReceiptStore + Send + 'static
{
}

impl<T> Backend for T where
    T: Store + RecipeStore + PlanStore + ClientStore + ReceiptStore + Send + 'static
{
}

/// The shared state of a running API: one store, used by one request at a
/// time, and the clock. A panic while the store is in use ends the process
/// (`panic = "abort"` in the release profile), so a poisoned lock or a
/// half-finished savepoint is never served from.
struct App<S, C> {
    store: Mutex<S>,
    clock: C,
}

impl<S, C> App<S, C> {
    fn store(&self) -> MutexGuard<'_, S> {
        self.store
            .lock()
            .expect("a request panicked while holding the store")
    }
}

impl<S: Backend, C> Lender for App<S, C> {
    type Store = S;

    fn lend<T>(&self, work: impl FnOnce(&S) -> T) -> T {
        work(&self.store())
    }
}

/// Serves the API on `listener` until the process is interrupted, then
/// finishes the requests in flight.
///
/// # Errors
/// When the listener fails to accept connections.
pub async fn serve<S: Backend, C: Clock + Send + Sync + 'static>(
    listener: tokio::net::TcpListener,
    store: S,
    clock: C,
    reader: impl ReceiptReader + Send + Sync + 'static,
) -> std::io::Result<()> {
    if let Ok(address) = listener.local_addr() {
        tracing::info!(%address, "serving the Spantry API");
    }
    axum::serve(listener, router(store, clock, reader))
        .with_graceful_shutdown(stop_requested())
        .await
}

/// Resolves when the process is asked to stop: Ctrl-C, or SIGTERM from a
/// service manager. A signal that cannot be listened for is logged and
/// left to its default action.
async fn stop_requested() {
    let interrupt = async {
        if let Err(error) = tokio::signal::ctrl_c().await {
            tracing::error!(%error, "cannot listen for Ctrl-C");
            std::future::pending::<()>().await;
        }
    };
    let terminate = async {
        match signal(SignalKind::terminate()) {
            Ok(mut terminate) => {
                terminate.recv().await;
            }
            Err(error) => {
                tracing::error!(%error, "cannot listen for SIGTERM");
                std::future::pending::<()>().await;
            }
        }
    };
    tokio::select! {
        () = interrupt => {}
        () = terminate => {}
    }
}

/// The API's routes over `store`, with `clock` telling the date and `reader`
/// reading the photos of receipts.
pub fn router<S: Backend, C: Clock + Send + Sync + 'static>(
    store: S,
    clock: C,
    reader: impl ReceiptReader + Send + Sync + 'static,
) -> Router {
    let app = Arc::new(App {
        store: Mutex::new(store),
        clock,
    });
    routes::routes(&app, receipts::routes(app.clone(), reader))
}
