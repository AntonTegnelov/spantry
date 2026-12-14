//! Spantry over HTTP: a JSON API with the same capabilities as the CLI.
//!
//! Requests take amounts, places and dates in the same text forms the CLI
//! accepts ("500 g", "fridge", "2026-12-24"), and responses render them the
//! same way.

mod error;
mod json;
mod routes;

use std::sync::{Arc, Mutex};

use axum::Router;
use spantry_domain::inventory::{Clock, Store};
use spantry_domain::kitchen::PlanStore;
use spantry_domain::recipe::RecipeStore;

pub use error::ApiError;

/// Everything the API needs from its store.
pub trait Backend: Store + RecipeStore + PlanStore + Send + 'static {}

impl<T: Store + RecipeStore + PlanStore + Send + 'static> Backend for T {}

/// The shared state of a running API: one store, used by one request at a
/// time, and the clock.
struct App<S, C> {
    store: Mutex<S>,
    clock: C,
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
) -> std::io::Result<()> {
    if let Ok(address) = listener.local_addr() {
        tracing::info!(%address, "serving the Spantry API");
    }
    axum::serve(listener, router(store, clock))
        .with_graceful_shutdown(async {
            if let Err(error) = tokio::signal::ctrl_c().await {
                tracing::error!(%error, "cannot listen for Ctrl-C; stop the process another way");
                std::future::pending::<()>().await;
            }
        })
        .await
}

/// The API's routes over `store`, with `clock` telling the date.
pub fn router<S: Backend, C: Clock + Send + Sync + 'static>(store: S, clock: C) -> Router {
    routes::routes(Arc::new(App {
        store: Mutex::new(store),
        clock,
    }))
}
