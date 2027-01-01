//! Who gets in: every request carries a client's key, and is logged under
//! that client's name.

use std::sync::Arc;
use std::time::Instant;

use axum::extract::{Request, State};
use axum::http::header::AUTHORIZATION;
use axum::middleware::Next;
use axum::response::Response;
use spantry_domain::access::{Access, Client, Clients};
use spantry_domain::inventory::Clock;

use crate::{ApiError, App, Backend};

/// Lets the request through when its key covers the routes of an agent.
pub async fn agent<S: Backend, C: Clock + Send + Sync + 'static>(
    State(app): State<Arc<App<S, C>>>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    admit(&app, Access::Agent, request, next).await
}

/// Lets the request through when its key covers everything.
pub async fn full<S: Backend, C: Clock + Send + Sync + 'static>(
    State(app): State<Arc<App<S, C>>>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    admit(&app, Access::Full, request, next).await
}

async fn admit<S: Backend, C: Clock>(
    app: &App<S, C>,
    needed: Access,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let started = Instant::now();
    let method = request.method().clone();
    let path = request.uri().path().to_owned();
    let client = match client(app, needed, &request) {
        Ok(client) => client,
        Err(refusal) => {
            tracing::warn!(%method, path, reason = %refusal, "refused a request");
            return Err(refusal);
        }
    };
    let response = next.run(request).await;
    tracing::info!(
        client = %client.name,
        %method,
        path,
        status = response.status().as_u16(),
        ms = started.elapsed().as_millis(),
        "answered"
    );
    Ok(response)
}

fn client<S: Backend, C: Clock>(
    app: &App<S, C>,
    needed: Access,
    request: &Request,
) -> Result<Client, ApiError> {
    let key = request
        .headers()
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
        .map(|(_, key)| key.trim())
        .ok_or_else(ApiError::no_key)?;
    let client = Clients::new(&*app.store())
        .with_key(key)?
        .ok_or_else(ApiError::unknown_key)?;
    if client.access.covers(needed) {
        Ok(client)
    } else {
        Err(ApiError::not_allowed(&client.name))
    }
}
