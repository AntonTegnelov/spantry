use anthropic::Client;
use anthropic::transport::mock::MockHttpClient;
use serde_json::{Value, json};
use spantry_claude::ClaudeReader;
use spantry_domain::inventory::{Category, ProductName};
use spantry_domain::receipt::{Care, Ore, Photo, ReaderError, Reading, ReceiptReader, Vocabulary};

/// A reply of the Messages API whose text is `text`.
fn reply(text: &str, stop_reason: &str) -> Value {
    json!({
        "id": "msg_1", "type": "message", "role": "assistant", "model": "claude-haiku-5-5",
        "content": [{"type": "text", "text": text}],
        "stop_reason": stop_reason, "stop_sequence": null,
        "usage": {"input_tokens": 1, "output_tokens": 1}
    })
}

async fn read(api: &MockHttpClient, care: Care) -> Result<Reading, ReaderError> {
    let client = Client::builder()
        .api_key("test-key")
        .max_retries(0)
        .http_client(api.clone())
        .build()
        .unwrap();
    let vocabulary = Vocabulary {
        products: vec![(
            ProductName::new("mjölk").unwrap(),
            Category::new("dairy").unwrap(),
        )],
        categories: vec![Category::new("dairy").unwrap()],
    };
    let photo = Photo::new(vec![0xff, 0xd8, 0xff]).unwrap();
    ClaudeReader::with_client(client)
        .read(&photo, &vocabulary, care)
        .await
}

fn answer() -> Value {
    json!({
        "shop": "Testbutiken", "bought_at": "2026-12-01T17:05", "total": "41,80",
        "lines": [
            {"printed": "MJÖLK 1,5L", "price": "39,80", "food": {
                "product": "mjölk", "category": "dairy", "count": 2, "pack": "1,5 l",
                "location": "fridge"}},
            {"printed": "OKÄND", "price": "0,00", "food": {
                "product": "okänd", "category": "påhittad", "count": 0, "pack": "lagom",
                "location": null}},
            {"printed": "PANT", "price": "2,00", "food": null}
        ]
    })
}

#[tokio::test]
async fn an_answer_becomes_a_reading() {
    let api = MockHttpClient::new();
    api.push_json(200, reply(&answer().to_string(), "end_turn"));

    let reading = read(&api, Care::Quick).await.unwrap();

    assert!(reading.adds_up());
    assert_eq!(reading.total, Ore(4180));
    assert_eq!(
        reading.bought_at.unwrap().to_string(),
        "2026-12-01 17:05:00"
    );
    let milk = reading.lines[0].food.as_ref().unwrap();
    assert_eq!((milk.count.get(), milk.pack), (2, "1,5 l".parse().ok()));
    let unknown = reading.lines[1].food.as_ref().unwrap();
    assert_eq!((&unknown.category, unknown.pack), (&None, None));
    assert_eq!(reading.lines[2].food, None);
}

#[tokio::test]
async fn care_decides_the_model_and_the_photo_goes_along() {
    for (care, model) in [
        (Care::Quick, "claude-haiku-5-5"),
        (Care::Thorough, "claude-sonnet-5-6"),
    ] {
        let api = MockHttpClient::new();
        api.push_json(200, reply(&answer().to_string(), "end_turn"));

        read(&api, care).await.unwrap();

        let sent: Value = serde_json::from_slice(&api.last_request().body).unwrap();
        assert_eq!(sent["model"], model);
        let content = &sent["messages"][0]["content"];
        assert_eq!(content[0]["source"]["media_type"], "image/jpeg");
        assert!(
            content[1]["text"]
                .as_str()
                .unwrap()
                .contains("mjölk (dairy)")
        );
        assert_eq!(sent["output_config"]["format"]["type"], "json_schema");
    }
}

#[tokio::test]
async fn a_cut_off_or_refused_answer_is_unusable() {
    for stop_reason in ["max_tokens", "refusal", "schema_enforcement_failed"] {
        let api = MockHttpClient::new();
        api.push_json(200, reply("{\"shop\":", stop_reason));

        let result = read(&api, Care::Quick).await;

        assert!(
            matches!(result, Err(ReaderError::Unusable(_))),
            "{stop_reason}"
        );
    }
}

#[tokio::test]
async fn an_error_from_the_api_is_reported_without_the_key() {
    let api = MockHttpClient::new();
    api.push_json(
        401,
        json!({"type": "error", "error": {"type": "authentication_error", "message": "invalid x-api-key"}}),
    );

    let error = read(&api, Care::Quick).await.unwrap_err();

    assert!(matches!(error, ReaderError::Unavailable(_)));
    assert!(!error.to_string().contains("test-key"), "{error}");
}
