//! How refusals and failures become HTTP responses.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use spantry_domain::conversion::ConversionError;
use spantry_domain::expiry::UnknownLocation;
use spantry_domain::inventory::{EmptyName, InventoryError, StoreError};
use spantry_domain::kitchen::KitchenError;
use spantry_domain::quantity::QuantityError;
use spantry_domain::recipe::{IngredientError, RecipeError, UnknownTag};

/// A response with a status and a message for the client. Store failures
/// are logged in full and reported only as an internal error.
#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    message: String,
}

#[derive(Serialize)]
struct Body {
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
        (
            self.status,
            Json(Body {
                error: self.message,
            }),
        )
            .into_response()
    }
}

impl From<InventoryError> for ApiError {
    fn from(error: InventoryError) -> Self {
        match error {
            InventoryError::Store(store) => ApiError::store(&store),
            InventoryError::ItemNotFound(_) => ApiError::not_found(&error),
            other => ApiError::bad_request(&other),
        }
    }
}

impl From<RecipeError> for ApiError {
    fn from(error: RecipeError) -> Self {
        match error {
            RecipeError::Store(store) => ApiError::store(&store),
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
    IngredientError
);
