use std::num::NonZeroU32;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use chrono::NaiveDate;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use spantry_domain::access::{Access, ClientName, Clients};
use spantry_domain::inventory::{Clock, ProductName};
use spantry_domain::receipt::{
    Care, Food, Ore, Photo, ReadLine, ReaderError, Reading, ReceiptReader, Vocabulary,
};
use spantry_sqlite::SqliteStore;
use tower::ServiceExt;

struct FixedClock;

impl Clock for FixedClock {
    fn today(&self) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 1).unwrap()
    }
}

/// Reads every photo as one bag and one pack of an unknown cheese.
struct OneCheese;

impl ReceiptReader for OneCheese {
    #[expect(
        clippy::unused_async_trait_impl,
        reason = "the prepared answer is there at once"
    )]
    async fn read(&self, _: &Photo, _: &Vocabulary, _: Care) -> Result<Reading, ReaderError> {
        let line = |printed: &str, price, food| ReadLine {
            printed: printed.to_owned(),
            price: Ore(price),
            food,
        };
        Ok(Reading {
            shop: None,
            bought_at: None,
            total: Ore(3290),
            lines: vec![
                line("PÅSE", 300, None),
                line(
                    "FETAOST",
                    2990,
                    Some(Food {
                        product: ProductName::new("fetaost").unwrap(),
                        category: None,
                        count: NonZeroU32::MIN,
                        pack: "150 g".parse().ok(),
                        location: None,
                    }),
                ),
            ],
        })
    }
}

/// An API with the client "owner", whose key [`call`] sends, and the client
/// "agent", whose key [`mcp`] sends.
fn api() -> Router {
    let store = SqliteStore::open_in_memory().unwrap();
    let clients = Clients::new(&store);
    for (name, access, entropy) in [
        ("owner", Access::Full, [1; 32]),
        ("agent", Access::Agent, [2; 32]),
    ] {
        let name = ClientName::new(name).unwrap();
        clients.add(name, access, &FixedClock, entropy).unwrap();
    }
    spantry_http::router(store, FixedClock, OneCheese)
}

/// The `Authorization` header of the client added with `entropy`.
fn key(entropy: u8) -> String {
    format!("Bearer spantry_{}", format!("{entropy:02x}").repeat(32))
}

async fn call(
    api: &Router,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("authorization", key(1));
    let request = match body {
        Some(body) => request
            .header("content-type", "application/json")
            .body(Body::from(body.to_string())),
        None => request.body(Body::empty()),
    }
    .unwrap();
    let response = api.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    (status, value)
}

#[tokio::test]
async fn an_added_item_is_listed_with_its_expiry() {
    let api = api();

    let (status, added) = call(&api, Method::POST, "/items", Some(json!({
        "product": "mjölk", "quantity": "1,5 l", "category": "dairy", "best_before": "2026-12-08"
    }))).await;
    let (_, listed) = call(&api, Method::GET, "/items", None).await;

    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(added["quantity"], "1,5 l");
    assert_eq!(added["location"], "fridge");
    assert_eq!(added["expires_on"], "2026-12-08");
    assert_eq!(added["days_left"], 7);
    assert_eq!(listed, json!([added]));
}

#[tokio::test]
async fn eating_all_of_an_item_finishes_it() {
    let api = api();
    call(
        &api,
        Method::POST,
        "/items",
        Some(json!({"product": "ägg", "quantity": "2 st", "category": "eggs"})),
    )
    .await;

    let (_, half) = call(
        &api,
        Method::POST,
        "/items/1/eat",
        Some(json!({"quantity": "1 st"})),
    )
    .await;
    let (_, rest) = call(&api, Method::POST, "/items/1/eat", Some(json!({}))).await;

    assert_eq!(half["result"], "remaining");
    assert_eq!(half["item"]["quantity"], "1 st");
    assert_eq!(
        rest,
        json!({"result": "finished", "item": {"id": 1, "product": "ägg", "quantity": "1 st"}})
    );
}

#[tokio::test]
async fn a_malformed_amount_is_a_bad_request_with_the_reason() {
    let api = api();

    let (status, body) = call(
        &api,
        Method::POST,
        "/items",
        Some(json!({
            "product": "mjölk", "quantity": "lots", "category": "dairy"
        })),
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].as_str().unwrap().contains("lots"), "{body}");
}

#[tokio::test]
async fn an_unknown_item_or_recipe_is_not_found() {
    let api = api();

    let (item, _) = call(&api, Method::POST, "/items/7/open", None).await;
    let (recipe, _) = call(&api, Method::GET, "/recipes/chili", None).await;
    let (plan, _) = call(&api, Method::GET, "/plan", None).await;

    assert_eq!(
        (item, recipe, plan),
        (
            StatusCode::NOT_FOUND,
            StatusCode::NOT_FOUND,
            StatusCode::NOT_FOUND
        )
    );
}

#[tokio::test]
async fn a_recipe_in_the_rotation_is_planned_cooked_and_shopped_for() {
    let api = api();
    call(
        &api,
        Method::POST,
        "/items",
        Some(json!({"product": "köttfärs", "quantity": "200 g", "category": "meat"})),
    )
    .await;
    let (created, recipe) = call(
        &api,
        Method::POST,
        "/recipes",
        Some(json!({
            "name": "Chili", "portions": 6, "tags": ["batch"], "ingredients": ["500 g köttfärs"]
        })),
    )
    .await;
    let (added, _) = call(&api, Method::PUT, "/rotation/chili", None).await;

    let (_, plan) = call(&api, Method::POST, "/plan", Some(json!({"portions": 6}))).await;
    let (_, list) = call(&api, Method::GET, "/shopping-list", None).await;
    let (_, cooked) = call(
        &api,
        Method::POST,
        "/cook",
        Some(json!({"recipe": "chili"})),
    )
    .await;
    let (_, rotation) = call(&api, Method::GET, "/rotation", None).await;

    assert_eq!(
        (created, added),
        (StatusCode::CREATED, StatusCode::NO_CONTENT)
    );
    assert_eq!(
        recipe["ingredients"],
        json!([{"product": "köttfärs", "quantity": "500 g"}])
    );
    assert_eq!(plan["start"], "2026-12-01");
    assert_eq!(plan["cooking"][0]["recipe"], "chili");
    assert_eq!(
        list,
        json!({"entries": [{"product": "köttfärs", "quantity": "300 g", "category": "meat", "held_in_another_unit": false}]})
    );
    assert_eq!(
        cooked["missing"],
        json!([{"product": "köttfärs", "quantity": "300 g", "reason": "not_in_stock"}])
    );
    assert_eq!(
        rotation,
        json!([{"name": "chili", "last_cooked": "2026-12-01"}])
    );
}

#[tokio::test]
async fn shelf_lives_and_conversions_can_be_set_and_read() {
    let api = api();

    call(
        &api,
        Method::PUT,
        "/shelf-lives",
        Some(json!({"category": "sauces", "location": "fridge", "opened": true, "days": 10})),
    )
    .await;
    let (_, conversion) = call(
        &api,
        Method::PUT,
        "/conversions",
        Some(json!({"product": "ägg", "from": "1 st", "to": "60 g"})),
    )
    .await;
    let (_, shelf_lives) = call(&api, Method::GET, "/shelf-lives", None).await;
    let (_, conversions) = call(&api, Method::GET, "/conversions", None).await;

    assert!(shelf_lives.as_array().unwrap().contains(
        &json!({"category": "sauces", "location": "fridge", "opened": true, "days": 10})
    ));
    assert_eq!(conversions, json!([conversion]));
}

#[tokio::test]
async fn a_request_the_api_cannot_read_is_a_bad_request_in_the_error_shape() {
    let api = api();

    let (bad_date, date_body) = call(
        &api,
        Method::POST,
        "/items",
        Some(json!({
            "product": "mjölk", "quantity": "1 l", "category": "dairy", "best_before": "2026-13-45"
        })),
    )
    .await;
    let (bad_id, id_body) = call(&api, Method::POST, "/items/abc/open", None).await;
    let (no_type, type_body) = call(&api, Method::POST, "/plan", None).await;

    assert_eq!(
        (bad_date, bad_id, no_type),
        (
            StatusCode::BAD_REQUEST,
            StatusCode::BAD_REQUEST,
            StatusCode::BAD_REQUEST
        )
    );
    for body in [date_body, id_body, type_body] {
        assert!(body["error"].is_string(), "{body}");
    }
}

#[tokio::test]
async fn refusals_do_not_tell_api_clients_to_run_cli_commands() {
    let api = api();

    let (_, plan) = call(&api, Method::GET, "/plan", None).await;
    let (_, new_plan) = call(&api, Method::POST, "/plan", Some(json!({"portions": 4}))).await;
    let (_, item) = call(
        &api,
        Method::POST,
        "/items",
        Some(json!({"product": "ost", "quantity": "1 st", "category": "dry goods"})),
    )
    .await;

    for body in [plan, new_plan, item] {
        assert!(
            !body["error"].as_str().unwrap().contains("spantry "),
            "{body}"
        );
    }
}

#[tokio::test]
async fn speech_can_eat_a_portion_and_take_out_an_item_by_name() {
    let api = api();
    call(
        &api,
        Method::POST,
        "/items",
        Some(json!({"product": "chili", "quantity": "2 st", "category": "cooked"})),
    )
    .await;
    call(
        &api,
        Method::POST,
        "/items",
        Some(json!({"product": "smör", "quantity": "500 g", "category": "dairy"})),
    )
    .await;

    let (_, left) = call(&api, Method::POST, "/products/chili/eat", Some(json!({}))).await;
    let (_, took) = call(
        &api,
        Method::POST,
        "/products/smör/take-out",
        Some(json!({"from": "fridge"})),
    )
    .await;
    let (none, _) = call(
        &api,
        Method::POST,
        "/products/smör/take-out",
        Some(json!({})),
    )
    .await;
    let (short, _) = call(
        &api,
        Method::POST,
        "/products/chili/eat",
        Some(json!({"quantity": "5 st"})),
    )
    .await;

    assert_eq!(left[0]["quantity"], "1 st");
    assert_eq!(took["quantity"], "500 g");
    assert_eq!(
        (none, short),
        (StatusCode::NOT_FOUND, StatusCode::BAD_REQUEST)
    );
}

#[tokio::test]
async fn a_misspelled_field_is_refused_instead_of_ignored() {
    let api = api();
    call(
        &api,
        Method::POST,
        "/items",
        Some(json!({"product": "chili", "quantity": "4 st", "category": "cooked"})),
    )
    .await;

    let (status, _) = call(
        &api,
        Method::POST,
        "/products/chili/eat",
        Some(json!({"amount": "3 st"})),
    )
    .await;
    let (_, items) = call(&api, Method::GET, "/items", None).await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(items[0]["quantity"], "4 st");
}

#[tokio::test]
async fn cooking_reports_the_byproducts_it_stored() {
    let api = api();
    let (_, recipe) = call(
        &api,
        Method::POST,
        "/recipes",
        Some(json!({
            "name": "bacon och ägg", "portions": 2, "tags": ["solo"],
            "ingredients": ["140 g bacon"], "byproducts": ["½ dl baconfett (condiments)"]
        })),
    )
    .await;
    let (refused, _) = call(
        &api,
        Method::POST,
        "/recipes",
        Some(json!({
            "name": "stekt fläsk", "portions": 2, "tags": ["solo"],
            "ingredients": ["300 g fläsk"], "byproducts": ["½ dl fläskfett (fett)"]
        })),
    )
    .await;

    let (_, cooked) = call(
        &api,
        Method::POST,
        "/cook",
        Some(json!({"recipe": "bacon och ägg"})),
    )
    .await;

    assert_eq!(
        recipe["byproducts"],
        json!([{"product": "baconfett", "quantity": "50 ml", "category": "condiments"}])
    );
    assert_eq!(refused, StatusCode::BAD_REQUEST);
    assert_eq!(cooked["byproducts"][0]["item"]["product"], "baconfett");
    assert_eq!(cooked["byproducts"][0]["used_in"], json!([]));
}

/// Sends one MCP request with the agent's key.
async fn mcp(api: &Router, method: &str, params: Value) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let request = Request::post("/mcp")
        .header("authorization", key(2))
        .header("host", "spantry.example.ts.net")
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .header("mcp-protocol-version", "2025-06-18")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = api.clone().oneshot(request).await.unwrap();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

async fn tool(api: &Router, name: &str, arguments: Value) -> (bool, String) {
    let params = json!({"name": name, "arguments": arguments});
    let reply = mcp(api, "tools/call", params).await;
    let result = &reply["result"];
    (
        result["isError"] == true,
        result["content"][0]["text"]
            .as_str()
            .unwrap_or_else(|| panic!("no text in {reply}"))
            .to_owned(),
    )
}

#[tokio::test]
async fn an_agent_plans_from_the_recipes_and_reads_what_to_buy() {
    let api = api();
    call(
        &api,
        Method::POST,
        "/recipes",
        Some(json!({
            "name": "Chili", "portions": 6, "tags": ["batch"], "ingredients": ["500 g köttfärs"]
        })),
    )
    .await;
    call(&api, Method::PUT, "/rotation/chili", None).await;

    let (early, reason) = tool(&api, "shopping_list", json!({})).await;
    let (refused, _) = tool(&api, "make_plan", json!({"portions": 6})).await;
    let (_, list) = tool(&api, "shopping_list", json!({})).await;
    let list: Value = serde_json::from_str(&list).unwrap();

    assert_eq!((early, reason.as_str()), (true, "there is no plan yet"));
    assert!(!refused);
    assert_eq!(list["entries"][0]["product"], "köttfärs");
    assert_eq!(list["entries"][0]["quantity"], "500 g");
}

#[tokio::test]
async fn the_agents_tools_can_change_nothing_but_the_plan() {
    let reply = mcp(&api(), "tools/list", json!({})).await;

    let mut tools: Vec<(&str, bool)> = reply["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| {
            (
                tool["name"].as_str().unwrap(),
                tool["annotations"]["readOnlyHint"] == true,
            )
        })
        .collect();
    tools.sort_unstable();
    assert_eq!(
        tools,
        [
            ("list_recipes", true),
            ("list_stock", true),
            ("make_plan", false),
            ("shopping_list", true),
            ("show_plan", true),
        ]
    );
}

async fn status(api: &Router, path: &str, authorization: Option<&str>) -> StatusCode {
    let mut request = Request::get(path);
    if let Some(value) = authorization {
        request = request.header("authorization", value);
    }
    let request = request.body(Body::empty()).unwrap();
    api.clone().oneshot(request).await.unwrap().status()
}

#[tokio::test]
async fn only_a_known_key_opens_the_api() {
    let api = api();

    assert_eq!(status(&api, "/items", None).await, StatusCode::UNAUTHORIZED);
    assert_eq!(status(&api, "/mcp", None).await, StatusCode::UNAUTHORIZED);
    assert_eq!(
        status(&api, "/items", Some(&key(9))).await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(status(&api, "/items", Some(&key(1))).await, StatusCode::OK);
}

#[tokio::test]
async fn an_agents_key_opens_only_the_agents_tools() {
    let api = api();

    assert_eq!(
        status(&api, "/items", Some(&key(2))).await,
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn the_health_check_needs_no_key() {
    assert_eq!(status(&api(), "/health", None).await, StatusCode::OK);
}

async fn send_photo(api: &Router, photo: &[u8]) -> (StatusCode, Value) {
    let request = Request::post("/receipts")
        .header("authorization", key(1))
        .body(Body::from(photo.to_vec()))
        .unwrap();
    let response = api.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[tokio::test]
async fn a_receipt_is_taken_in_and_its_waiting_line_answered() {
    let api = api();
    let photo = [0xff, 0xd8, 0xff];

    let (created, receipt) = send_photo(&api, &photo).await;
    let (repeated, _) = send_photo(&api, &photo).await;
    let (_, waiting) = call(&api, Method::GET, "/receipt-lines", None).await;
    let id = &waiting[0]["id"];
    let accept = format!("/receipt-lines/{id}/accept");
    let (_, accepted) = call(
        &api,
        Method::POST,
        &accept,
        Some(json!({"category": "dairy"})),
    )
    .await;
    let (_, items) = call(&api, Method::GET, "/items", None).await;

    assert_eq!((created, repeated), (StatusCode::CREATED, StatusCode::OK));
    assert_eq!(receipt["lines"][0]["state"], "skipped");
    assert_eq!(receipt["total"], "32,90");
    assert_eq!(accepted[0]["state"], "stocked");
    assert_eq!(items[0]["quantity"], "150 g");
}

#[tokio::test]
async fn a_file_that_is_no_photo_is_refused_with_the_reason() {
    let (status, body) = send_photo(&api(), b"%PDF-1.7").await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].as_str().unwrap().contains("JPEG"), "{body}");
}
