//! The routes: each parses its request, calls one domain method and renders
//! the result.

use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::middleware::from_fn_with_state;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use spantry_domain::conversion::Conversion;
use spantry_domain::expiry::Location;
use spantry_domain::inventory::{
    AddItem, Category, Clock, Inventory, ItemId, ProductName, ShelfLife,
};
use spantry_domain::kitchen::{CookRequest, DEFAULT_PLAN_DAYS, Demand, Kitchen};
use spantry_domain::quantity::Quantity;
use spantry_domain::recipe::{Byproduct, Cookbook, Ingredient, Recipe, RecipeName, Tag};

use crate::error::{Body, Params, Segment};
use crate::{ApiError, App, Backend, gate, json, mcp};

type Shared<S, C> = State<Arc<App<S, C>>>;
type Reply<T> = Result<Json<T>, ApiError>;

/// Every route: these, and `receipts`, which has a reader to hold.
pub fn routes<S: Backend, C: Clock + Send + Sync + 'static>(
    app: &Arc<App<S, C>>,
    receipts: Router,
) -> Router {
    let owner = Router::new()
        .route("/items", get(list_items).post(add_item))
        .route("/items/{id}", axum::routing::delete(discard_item))
        .route("/items/{id}/open", post(open_item))
        .route("/items/{id}/move", post(move_item))
        .route("/items/{id}/eat", post(eat_item))
        .route("/products/{name}/eat", post(eat_product))
        .route("/products/{name}/take-out", post(take_out))
        .route("/shelf-lives", get(list_shelf_lives).put(set_shelf_life))
        .route("/conversions", get(list_conversions).put(set_conversion))
        .route("/recipes", get(list_recipes).post(add_recipe))
        .route("/recipes/{name}", get(show_recipe).delete(remove_recipe))
        .route("/rotation", get(list_rotation))
        .route(
            "/rotation/{name}",
            put(add_to_rotation).delete(remove_from_rotation),
        )
        .route("/cook", post(cook))
        .route("/plan", get(show_plan).post(new_plan))
        .route("/shopping-list", get(shopping_list))
        .with_state(app.clone())
        .merge(receipts)
        .route_layer(from_fn_with_state(app.clone(), gate::full::<S, C>));
    let agents = Router::new()
        .route_service("/mcp", mcp::service(app.clone()))
        .route_layer(from_fn_with_state(app.clone(), gate::agent::<S, C>));
    Router::new()
        .route("/health", get(health))
        .with_state(app.clone())
        .merge(owner)
        .merge(agents)
}

/// Whether the server and its database work, for whoever keeps it running.
async fn health<S: Backend, C: Clock>(State(app): Shared<S, C>) -> Reply<json::Health> {
    app.store().clients()?;
    Ok(Json(json::Health {
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
    }))
}

pub async fn list_items<S: Backend, C: Clock>(
    State(app): Shared<S, C>,
) -> Reply<Vec<json::ItemJson>> {
    let store = app.store();
    let views = Inventory::new(&*store, &app.clock).list()?;
    Ok(Json(views.iter().map(json::ItemJson::from).collect()))
}

async fn add_item<S: Backend, C: Clock>(
    State(app): Shared<S, C>,
    Body(request): Body<json::AddItem>,
) -> Result<(StatusCode, Json<json::ItemJson>), ApiError> {
    let add = AddItem {
        product: ProductName::new(&request.product)?,
        category: request.category.as_deref().map(Category::new).transpose()?,
        quantity: request.quantity.parse::<Quantity>()?,
        location: match request.location {
            Some(text) => text.parse::<Location>()?,
            None => Location::default(),
        },
        printed_best_before: request.best_before,
    };
    let store = app.store();
    let view = Inventory::new(&*store, &app.clock).add(add)?;
    Ok((StatusCode::CREATED, Json((&view).into())))
}

async fn open_item<S: Backend, C: Clock>(
    State(app): Shared<S, C>,
    Segment(id): Segment<i64>,
) -> Reply<json::ItemJson> {
    let store = app.store();
    let view = Inventory::new(&*store, &app.clock).open(ItemId(id))?;
    Ok(Json((&view).into()))
}

async fn move_item<S: Backend, C: Clock>(
    State(app): Shared<S, C>,
    Segment(id): Segment<i64>,
    Body(request): Body<json::MoveItem>,
) -> Reply<json::ItemJson> {
    let location: Location = request.location.parse()?;
    let store = app.store();
    let view = Inventory::new(&*store, &app.clock).move_to(ItemId(id), location)?;
    Ok(Json((&view).into()))
}

async fn eat_item<S: Backend, C: Clock>(
    State(app): Shared<S, C>,
    Segment(id): Segment<i64>,
    Body(request): Body<json::EatItem>,
) -> Reply<json::Eaten> {
    let quantity = request
        .quantity
        .as_deref()
        .map(str::parse::<Quantity>)
        .transpose()?;
    let store = app.store();
    let consumed = Inventory::new(&*store, &app.clock).consume(ItemId(id), quantity)?;
    Ok(Json((&consumed).into()))
}

async fn discard_item<S: Backend, C: Clock>(
    State(app): Shared<S, C>,
    Segment(id): Segment<i64>,
) -> Reply<json::RemovedItem> {
    let store = app.store();
    let item = Inventory::new(&*store, &app.clock).discard(ItemId(id))?;
    Ok(Json((&item).into()))
}

async fn eat_product<S: Backend, C: Clock>(
    State(app): Shared<S, C>,
    Segment(name): Segment<String>,
    Body(request): Body<json::EatProduct>,
) -> Reply<Vec<json::ItemJson>> {
    let product = ProductName::new(&name)?;
    let quantity = request
        .quantity
        .as_deref()
        .map(str::parse::<Quantity>)
        .transpose()?;
    let store = app.store();
    let left = Inventory::new(&*store, &app.clock).eat_product(&product, quantity)?;
    Ok(Json(left.iter().map(json::ItemJson::from).collect()))
}

async fn take_out<S: Backend, C: Clock>(
    State(app): Shared<S, C>,
    Segment(name): Segment<String>,
    Body(request): Body<json::TakeOut>,
) -> Reply<json::RemovedItem> {
    let product = ProductName::new(&name)?;
    let from = request
        .from
        .as_deref()
        .map(str::parse::<Location>)
        .transpose()?;
    let store = app.store();
    let item = Inventory::new(&*store, &app.clock).take_out(&product, from)?;
    Ok(Json((&item).into()))
}

async fn list_shelf_lives<S: Backend, C: Clock>(
    State(app): Shared<S, C>,
) -> Reply<Vec<json::ShelfLifeJson>> {
    let store = app.store();
    let rows = Inventory::new(&*store, &app.clock).shelf_lives()?;
    Ok(Json(rows.iter().map(json::ShelfLifeJson::from).collect()))
}

async fn set_shelf_life<S: Backend, C: Clock>(
    State(app): Shared<S, C>,
    Body(request): Body<json::SetShelfLife>,
) -> Reply<json::ShelfLifeJson> {
    let shelf_life = ShelfLife {
        category: Category::new(&request.category)?,
        location: request.location.parse()?,
        opened: request.opened,
        days: request.days,
    };
    let store = app.store();
    Inventory::new(&*store, &app.clock).set_shelf_life(&shelf_life)?;
    Ok(Json((&shelf_life).into()))
}

async fn list_conversions<S: Backend, C: Clock>(
    State(app): Shared<S, C>,
) -> Reply<Vec<json::ConversionJson>> {
    let store = app.store();
    let rows = Inventory::new(&*store, &app.clock).conversions()?;
    Ok(Json(rows.iter().map(json::ConversionJson::from).collect()))
}

async fn set_conversion<S: Backend, C: Clock>(
    State(app): Shared<S, C>,
    Body(request): Body<json::SetConversion>,
) -> Reply<json::ConversionJson> {
    let product = ProductName::new(&request.product)?;
    let conversion = Conversion::new(request.from.parse()?, request.to.parse()?)?;
    let store = app.store();
    Inventory::new(&*store, &app.clock).set_conversion(&product, conversion)?;
    Ok(Json((&(product, conversion)).into()))
}

pub async fn list_recipes<S: Backend, C: Clock>(
    State(app): Shared<S, C>,
    Params(filter): Params<json::RecipeFilter>,
) -> Reply<Vec<json::RecipeJson>> {
    let tag = filter.tag.as_deref().map(str::parse::<Tag>).transpose()?;
    let store = app.store();
    let recipes = Cookbook::new(&*store).list(tag)?;
    Ok(Json(recipes.iter().map(json::RecipeJson::from).collect()))
}

async fn add_recipe<S: Backend, C: Clock>(
    State(app): Shared<S, C>,
    Body(request): Body<json::AddRecipe>,
) -> Result<(StatusCode, Json<json::RecipeJson>), ApiError> {
    let tags = request
        .tags
        .iter()
        .map(|text| text.parse::<Tag>())
        .collect::<Result<Vec<_>, _>>()?;
    let ingredients = request
        .ingredients
        .iter()
        .map(|text| text.parse::<Ingredient>())
        .collect::<Result<Vec<_>, _>>()?;
    let byproducts = request
        .byproducts
        .iter()
        .map(|text| text.parse::<Byproduct>())
        .collect::<Result<Vec<_>, _>>()?;
    let recipe = Recipe::new(
        RecipeName::new(&request.name)?,
        request.portions,
        tags,
        ingredients,
    )?
    .with_byproducts(byproducts)?;
    let store = app.store();
    let recipe = Cookbook::new(&*store).add(recipe)?;
    Ok((StatusCode::CREATED, Json((&recipe).into())))
}

async fn show_recipe<S: Backend, C: Clock>(
    State(app): Shared<S, C>,
    Segment(name): Segment<String>,
) -> Reply<json::RecipeJson> {
    let name = RecipeName::new(&name)?;
    let store = app.store();
    let recipe = Cookbook::new(&*store).recipe(&name)?;
    Ok(Json((&recipe).into()))
}

async fn remove_recipe<S: Backend, C: Clock>(
    State(app): Shared<S, C>,
    Segment(name): Segment<String>,
) -> Reply<json::RecipeJson> {
    let name = RecipeName::new(&name)?;
    let store = app.store();
    let recipe = Cookbook::new(&*store).remove(&name)?;
    Ok(Json((&recipe).into()))
}

async fn list_rotation<S: Backend, C: Clock>(
    State(app): Shared<S, C>,
) -> Reply<Vec<json::RotationDish>> {
    let store = app.store();
    let rotation = Kitchen::new(&*store, &app.clock).rotation()?;
    Ok(Json(
        rotation.iter().map(json::RotationDish::from).collect(),
    ))
}

async fn add_to_rotation<S: Backend, C: Clock>(
    State(app): Shared<S, C>,
    Segment(name): Segment<String>,
) -> Result<StatusCode, ApiError> {
    let name = RecipeName::new(&name)?;
    let store = app.store();
    Cookbook::new(&*store).add_to_rotation(&name)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn remove_from_rotation<S: Backend, C: Clock>(
    State(app): Shared<S, C>,
    Segment(name): Segment<String>,
) -> Result<StatusCode, ApiError> {
    let name = RecipeName::new(&name)?;
    let store = app.store();
    Cookbook::new(&*store).remove_from_rotation(&name)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn cook<S: Backend, C: Clock>(
    State(app): Shared<S, C>,
    Body(request): Body<json::Cook>,
) -> Reply<json::CookedJson> {
    let request = CookRequest {
        recipe: RecipeName::new(&request.recipe)?,
        batches: request.batches.unwrap_or(1),
        freeze: request.freeze.unwrap_or(0),
    };
    let store = app.store();
    let cooked = Kitchen::new(&*store, &app.clock).cook(&request)?;
    Ok(Json((&cooked).into()))
}

pub async fn new_plan<S: Backend, C: Clock>(
    State(app): Shared<S, C>,
    Body(request): Body<json::NewPlan>,
) -> Reply<json::PlanJson> {
    let demand = Demand {
        start: request.start.unwrap_or_else(|| app.clock.today()),
        days: request.days.unwrap_or(DEFAULT_PLAN_DAYS),
        portions: request.portions,
    };
    let store = app.store();
    let plan = Kitchen::new(&*store, &app.clock).plan(demand)?;
    Ok(Json((&plan).into()))
}

pub async fn show_plan<S: Backend, C: Clock>(State(app): Shared<S, C>) -> Reply<json::PlanJson> {
    let store = app.store();
    let plan = Kitchen::new(&*store, &app.clock)
        .current_plan()?
        .ok_or(spantry_domain::kitchen::KitchenError::NoPlan)?;
    Ok(Json((&plan).into()))
}

pub async fn shopping_list<S: Backend, C: Clock>(
    State(app): Shared<S, C>,
) -> Reply<json::ShoppingListJson> {
    let store = app.store();
    let list = Kitchen::new(&*store, &app.clock).shopping_list()?;
    Ok(Json((&list).into()))
}
