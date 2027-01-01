//! How refusals and failures become HTTP responses.

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{FromRequest, FromRequestParts};
use axum::http::header::WWW_AUTHENTICATE;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use spantry_domain::access::{AccessError, ClientName};
use spantry_domain::conversion::ConversionError;
use spantry_domain::expiry::UnknownLocation;
use spantry_domain::inventory::{EmptyName, InventoryError, StoreError};
use spantry_domain::kitchen::KitchenError;
use spantry_domain::quantity::QuantityError;
use spantry_domain::receipt::{PhotoError, ReaderError, ReceiptError};
use spantry_domain::recipe::{ByproductError, IngredientError, RecipeError, UnknownTag};

/// A response with a status and a message for the client. Store failures
/// are logged in full and reported only as an internal error.
#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    message: String,
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

#[derive(Serialize)]
struct ErrorBody {
    error: String,
}

impl ApiError {
    fn bad_request(error: &impl std::fmt::Display) -> Self {
        ApiError {
            status: StatusCode::BAD_REQUEST,
            message: error.to_string(),
        }
    }

    fn not_found(error: &impl std::fmt::Display) -> Self {
        ApiError {
            status: StatusCode::NOT_FOUND,
            message: error.to_string(),
        }
    }

    pub(crate) fn no_key() -> Self {
        ApiError {
            status: StatusCode::UNAUTHORIZED,
            message: "send the key of a client as `Authorization: Bearer <key>`".to_owned(),
        }
    }

    pub(crate) fn unknown_key() -> Self {
        ApiError {
            status: StatusCode::UNAUTHORIZED,
            message: "no client has this key".to_owned(),
        }
    }

    pub(crate) fn not_allowed(client: &ClientName) -> Self {
        ApiError {
            status: StatusCode::FORBIDDEN,
            message: format!("the key of {client} does not open this"),
        }
    }

    fn store(error: &StoreError) -> Self {
        tracing::error!(%error, "store failure");
        ApiError {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: "internal error".to_owned(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut response = (
            self.status,
            Json(ErrorBody {
                error: self.message,
            }),
        )
            .into_response();
        if self.status == StatusCode::UNAUTHORIZED {
            response
                .headers_mut()
                .insert(WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        }
        response
    }
}

impl From<StoreError> for ApiError {
    fn from(error: StoreError) -> Self {
        ApiError::store(&error)
    }
}

impl From<AccessError> for ApiError {
    fn from(error: AccessError) -> Self {
        match error {
            AccessError::Store(store) => ApiError::store(&store),
            other => ApiError::bad_request(&other),
        }
    }
}

impl From<InventoryError> for ApiError {
    fn from(error: InventoryError) -> Self {
        match error {
            InventoryError::Store(store) => ApiError::store(&store),
            InventoryError::ItemNotFound(_) | InventoryError::NoneStored { .. } => {
                ApiError::not_found(&error)
            }
            other => ApiError::bad_request(&other),
        }
    }
}

impl From<RecipeError> for ApiError {
    fn from(error: RecipeError) -> Self {
        match error {
            RecipeError::Store(store) => ApiError::store(&store),
            RecipeError::Inventory(inventory) => inventory.into(),
            RecipeError::NotFound(_) => ApiError::not_found(&error),
            other => ApiError::bad_request(&other),
        }
    }
}

impl From<KitchenError> for ApiError {
    fn from(error: KitchenError) -> Self {
        match error {
            KitchenError::Store(store) => ApiError::store(&store),
            KitchenError::Recipe(recipe) => recipe.into(),
            KitchenError::Inventory(inventory) => inventory.into(),
            KitchenError::NoPlan => ApiError::not_found(&error),
            other => ApiError::bad_request(&other),
        }
    }
}

impl From<ReceiptError> for ApiError {
    fn from(error: ReceiptError) -> Self {
        match error {
            ReceiptError::Store(store) => ApiError::store(&store),
            ReceiptError::Inventory(inventory) => inventory.into(),
            ReceiptError::Reader(reader) => {
                tracing::error!(error = %reader, "cannot read a receipt");
                ApiError {
                    status: match reader {
                        ReaderError::NotSetUp => StatusCode::SERVICE_UNAVAILABLE,
                        ReaderError::Unavailable(_) | ReaderError::Unusable(_) => {
                            StatusCode::BAD_GATEWAY
                        }
                    },
                    message: reader.to_string(),
                }
            }
            ReceiptError::ReceiptNotFound(_) | ReceiptError::LineNotFound(_) => {
                ApiError::not_found(&error)
            }
            other => ApiError::bad_request(&other),
        }
    }
}

/// A JSON request body; one that cannot be read is a 400 in the API's error
/// shape.
#[derive(FromRequest)]
#[from_request(via(axum::Json), rejection(ApiError))]
pub struct Body<T>(pub T);

/// Path parameters; ones that cannot be read are a 400 in the API's error
/// shape.
#[derive(FromRequestParts)]
#[from_request(via(axum::extract::Path), rejection(ApiError))]
pub struct Segment<T>(pub T);

/// Query parameters; ones that cannot be read are a 400 in the API's error
/// shape.
#[derive(FromRequestParts)]
#[from_request(via(axum::extract::Query), rejection(ApiError))]
pub struct Params<T>(pub T);

impl From<JsonRejection> for ApiError {
    fn from(rejection: JsonRejection) -> Self {
        ApiError::bad_request(&rejection.body_text())
    }
}

impl From<PathRejection> for ApiError {
    fn from(rejection: PathRejection) -> Self {
        ApiError::bad_request(&rejection.body_text())
    }
}

impl From<QueryRejection> for ApiError {
    fn from(rejection: QueryRejection) -> Self {
        ApiError::bad_request(&rejection.body_text())
    }
}

macro_rules! bad_request_from {
    ($($error:ty),*) => {
        $(impl From<$error> for ApiError {
            fn from(error: $error) -> Self {
                ApiError::bad_request(&error)
            }
        })*
    };
}

bad_request_from!(
    QuantityError,
    ConversionError,
    EmptyName,
    UnknownLocation,
    UnknownTag,
    IngredientError,
    ByproductError,
    PhotoError
);
