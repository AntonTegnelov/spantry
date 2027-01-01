//! The routes for receipts. They have a state of their own, because only they
//! need the receipt reader.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use spantry_domain::expiry::Location;
use spantry_domain::inventory::{Category, Clock, ProductName};
use spantry_domain::quantity::Quantity;
use spantry_domain::receipt::{Answer, LineId, Photo, ReceiptId, ReceiptReader, Receipts, take_in};

use crate::error::{Body, Segment};
use crate::{ApiError, App, Backend, json};

struct Counter<S, C, R> {
    app: Arc<App<S, C>>,
    reader: R,
}

type Shared<S, C, R> = State<Arc<Counter<S, C, R>>>;

pub fn routes<S, C, R>(app: Arc<App<S, C>>, reader: R) -> Router
where
    S: Backend,
    C: Clock + Send + Sync + 'static,
    R: ReceiptReader + Send + Sync + 'static,
{
    Router::new()
        // One byte more than is accepted, so that a photo just over the
        // limit is refused with the reason.
        .route(
            "/receipts",
            post(read_receipt).layer(DefaultBodyLimit::max(Photo::MAX_BYTES + 1)),
        )
        .route("/receipts/{id}", get(show_receipt))
        .route("/receipt-lines", get(list_waiting))
        .route("/receipt-lines/{id}/accept", post(accept_line))
        .route("/receipt-lines/{id}/skip", post(skip_line))
        .with_state(Arc::new(Counter { app, reader }))
}

/// Takes the photo itself as the body, whatever its content type says.
async fn read_receipt<S: Backend, C: Clock, R: ReceiptReader>(
    State(counter): Shared<S, C, R>,
    bytes: Bytes,
) -> Result<(StatusCode, Json<json::ReceiptJson>), ApiError> {
    let photo = Photo::new(bytes.into())?;
    let app = &*counter.app;
    let taken_in = take_in(app, &app.clock, &counter.reader, &photo).await?;
    let status = if taken_in.known {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    Ok((status, Json((&taken_in.receipt).into())))
}

async fn show_receipt<S: Backend, C: Clock, R>(
    State(counter): Shared<S, C, R>,
    Segment(id): Segment<i64>,
) -> Result<Json<json::ReceiptJson>, ApiError> {
    let store = counter.app.store();
    let receipt = Receipts::new(&*store, &counter.app.clock).receipt(ReceiptId(id))?;
    Ok(Json((&receipt).into()))
}

async fn list_waiting<S: Backend, C: Clock, R>(
    State(counter): Shared<S, C, R>,
) -> Result<Json<Vec<json::LineJson>>, ApiError> {
    let store = counter.app.store();
    let lines = Receipts::new(&*store, &counter.app.clock).waiting()?;
    Ok(Json(lines.iter().map(json::LineJson::from).collect()))
}

async fn accept_line<S: Backend, C: Clock, R>(
    State(counter): Shared<S, C, R>,
    Segment(id): Segment<i64>,
    Body(request): Body<json::AcceptLine>,
) -> Result<Json<Vec<json::LineJson>>, ApiError> {
    let answer = Answer {
        product: request
            .product
            .as_deref()
            .map(ProductName::new)
            .transpose()?,
        category: request.category.as_deref().map(Category::new).transpose()?,
        quantity: request
            .quantity
            .map(|text| text.parse::<Quantity>())
            .transpose()?,
        location: request
            .location
            .map(|text| text.parse::<Location>())
            .transpose()?,
    };
    let store = counter.app.store();
    let lines = Receipts::new(&*store, &counter.app.clock).accept(LineId(id), answer)?;
    Ok(Json(lines.iter().map(json::LineJson::from).collect()))
}

async fn skip_line<S: Backend, C: Clock, R>(
    State(counter): Shared<S, C, R>,
    Segment(id): Segment<i64>,
) -> Result<Json<Vec<json::LineJson>>, ApiError> {
    let store = counter.app.store();
    let lines = Receipts::new(&*store, &counter.app.clock).skip(LineId(id))?;
    Ok(Json(lines.iter().map(json::LineJson::from).collect()))
}
