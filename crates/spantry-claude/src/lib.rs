//! Reads photos of receipts with Claude: Haiku for a quick reading, Sonnet
//! for a thorough one.

mod answer;

use std::time::Duration;

use anthropic::Client;
use anthropic::types::messages::{
    Base64ImageSourceMediaType, ContentBlockParam, EffortLevel, ImageBlockParam, JsonOutputFormat,
    MessageCreateParams, MessageParam, Model, OutputConfig, OutputError,
};
use spantry_domain::receipt::{
    Care, Photo, PhotoFormat, ReaderError, Reading, ReceiptReader, Vocabulary,
};

use answer::Answer;

const INSTRUCTIONS: &str = include_str!("instructions.md");

/// Enough for a long receipt and the thinking before it.
const MAX_TOKENS: i64 = 16_000;

/// A receipt reader that asks Claude.
pub struct ClaudeReader {
    client: Client,
}

impl ClaudeReader {
    /// A reader that pays with the API key `key`.
    ///
    /// # Errors
    /// [`ReaderError::Unavailable`] when no HTTP client can be made.
    pub fn new(key: &str) -> Result<Self, ReaderError> {
        Client::builder()
            .api_key(key)
            .timeout(Duration::from_secs(120))
            .build()
            .map(Self::with_client)
            .map_err(|error| ReaderError::Unavailable(error.into()))
    }

    /// A reader that uses a client set up elsewhere.
    #[must_use]
    pub fn with_client(client: Client) -> Self {
        ClaudeReader { client }
    }
}

impl ReceiptReader for ClaudeReader {
    async fn read(
        &self,
        photo: &Photo,
        vocabulary: &Vocabulary,
        care: Care,
    ) -> Result<Reading, ReaderError> {
        let (model, effort) = match care {
            Care::Quick => (Model::ClaudeHaiku5_5, EffortLevel::Low),
            Care::Thorough => (Model::ClaudeSonnet5_6, EffortLevel::Medium),
        };
        let image = ImageBlockParam::from_bytes(
            photo.bytes(),
            match photo.format() {
                PhotoFormat::Jpeg => Base64ImageSourceMediaType::Jpeg,
                PhotoFormat::Png => Base64ImageSourceMediaType::Png,
                PhotoFormat::WebP => Base64ImageSourceMediaType::WebP,
            },
        );
        let question = MessageParam::user([
            ContentBlockParam::from(image),
            ContentBlockParam::text(question(vocabulary)),
        ]);
        let params = MessageCreateParams::new(model.clone(), [question], MAX_TOKENS)
            .system(INSTRUCTIONS)
            .output_config(
                OutputConfig::new()
                    .format(JsonOutputFormat::for_type::<Answer>())
                    .effort(effort),
            );
        let reply = self
            .client
            .messages()
            .create(params)
            .await
            .map_err(|error| ReaderError::Unavailable(error.into()))?;
        tracing::info!(
            model = model.as_str(),
            input_tokens = reply.usage.input_tokens,
            output_tokens = reply.usage.output_tokens,
            "read a receipt"
        );
        let answer = reply
            .parse_output::<Answer>()
            .map_err(|error| match error {
                // Its message can quote the receipt, which does not belong in a log.
                OutputError::Mismatch(_) => {
                    ReaderError::Unusable("the answer does not have the agreed form".into())
                }
                other => ReaderError::Unusable(other.into()),
            })?;
        answer
            .into_reading(vocabulary)
            .map_err(|error| ReaderError::Unusable(error.into()))
    }
}

fn question(vocabulary: &Vocabulary) -> String {
    let products: Vec<String> = vocabulary
        .products
        .iter()
        .map(|(product, category)| format!("{product} ({category})"))
        .collect();
    let categories: Vec<&str> = vocabulary
        .categories
        .iter()
        .map(spantry_domain::inventory::Category::as_str)
        .collect();
    format!(
        "Read this receipt.\n\n<known_products>\n{}\n</known_products>\n\n<categories>\n{}\n</categories>",
        products.join("\n"),
        categories.join("\n")
    )
}
