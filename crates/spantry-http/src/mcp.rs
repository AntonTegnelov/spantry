//! The MCP endpoint: what an agent may see and do, as tools over the same
//! handlers as the JSON routes.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock};
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ServerHandler, tool, tool_handler, tool_router};
use serde::Serialize;
use spantry_domain::inventory::Clock;

use crate::error::{Body, Params};
use crate::{ApiError, App, Backend, json, routes};

/// The MCP server for one request. It keeps nothing between requests.
pub struct Agent<S, C>(Arc<App<S, C>>);

/// Serves the tools over streamable HTTP, without sessions. Only requests
/// addressed to this machine are answered, and none that a web page sends,
/// so a site open in the owner's browser cannot reach the tools.
pub fn service<S: Backend, C: Clock + Send + Sync + 'static>(
    app: Arc<App<S, C>>,
) -> StreamableHttpService<Agent<S, C>, LocalSessionManager> {
    StreamableHttpService::new(
        move || Ok(Agent(app.clone())),
        Arc::new(LocalSessionManager::default()),
        StreamableHttpServerConfig::default()
            .with_legacy_session_mode(false)
            .with_json_response(true)
            .enforce_origin_validation(),
    )
}

#[tool_router]
impl<S: Backend, C: Clock + Send + Sync + 'static> Agent<S, C> {
    /// The food at home, soonest expiry first: amount, place, and days left.
    #[tool(annotations(read_only_hint = true))]
    async fn list_stock(&self) -> CallToolResult {
        result(routes::list_items(State(self.0.clone())).await)
    }

    /// The recipes, or those with one tag: batch (matlådor), solo or party.
    /// Amounts are for one batch.
    #[tool(annotations(read_only_hint = true))]
    async fn list_recipes(
        &self,
        Parameters(filter): Parameters<json::RecipeFilter>,
    ) -> CallToolResult {
        result(routes::list_recipes(State(self.0.clone()), Params(filter)).await)
    }

    /// The current meal plan: the dishes to cook, when, and what is cooked.
    #[tool(annotations(read_only_hint = true))]
    async fn show_plan(&self) -> CallToolResult {
        result(routes::show_plan(State(self.0.clone())).await)
    }

    /// Plan the cooking for the coming days from the stock and the rotation
    /// of batch dishes. This replaces the current plan.
    #[tool(annotations(read_only_hint = false, destructive_hint = true))]
    async fn make_plan(&self, Parameters(plan): Parameters<json::NewPlan>) -> CallToolResult {
        result(routes::new_plan(State(self.0.clone()), Body(plan)).await)
    }

    /// What to buy so that the current plan can be cooked, beyond what is at
    /// home. An order starts from this list.
    #[tool(annotations(read_only_hint = true))]
    async fn shopping_list(&self) -> CallToolResult {
        result(routes::shopping_list(State(self.0.clone())).await)
    }
}

#[expect(
    clippy::unused_async_trait_impl,
    reason = "tool_handler generates the methods"
)]
#[tool_handler(
    name = "spantry",
    instructions = "Spantry knows the food at home, the recipes and the meal plan. \
        Nothing here buys anything: propose an order to the owner, who places it."
)]
impl<S: Backend, C: Clock + Send + Sync + 'static> ServerHandler for Agent<S, C> {}

/// A reply as the JSON text a model reads, or a refusal with its reason.
fn result<T: Serialize>(reply: Result<Json<T>, ApiError>) -> CallToolResult {
    match reply {
        Ok(Json(value)) => match ContentBlock::json(value) {
            Ok(content) => CallToolResult::success(vec![content]),
            Err(error) => {
                tracing::error!(%error, "cannot serialize a tool result");
                CallToolResult::error(vec![ContentBlock::text("internal error")])
            }
        },
        Err(error) => CallToolResult::error(vec![ContentBlock::text(error.to_string())]),
    }
}
