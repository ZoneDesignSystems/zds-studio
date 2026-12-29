//! Claude, through Anthropic's own library.

use super::{Call, Done, Model, read_arguments};
use crate::Tool;
use anthropic::{
    ApiErrorKind, CallError, Client, StreamError,
    types::models::ModelListParams,
    types::beta::messages::{
        BetaCacheControl, BetaContentBlock, BetaContentBlockParam, BetaEffortLevel, BetaFallbacksParam, BetaMessageParam, BetaOutputConfig, BetaStopReason,
        BetaTool, BetaToolInputSchema, BetaToolResultBlockParam, MessageCreateParams,
    },
};
use serde_json::Value;

pub(super) struct Talk {
    client: Client,
    params: MessageCreateParams,
}

fn client(model: &Model) -> Result<Client, String> {
    let key = model.key.as_deref().filter(|k| !k.is_empty()).ok_or("Claude needs a key. Add it in the settings.")?;
    anthropic::ClientBuilder::new().api_key(key).base_url(model.address()?).build().map_err(|e| format!("Claude cannot be used: {e}"))
}

fn explain(error: &CallError) -> String {
    match error {
        CallError::Api(e) => match e.kind() {
            ApiErrorKind::Authentication | ApiErrorKind::PermissionDenied => "Anthropic did not accept the key. Check it in the settings.".into(),
            ApiErrorKind::RateLimit => "Anthropic says that a limit was reached. Wait a little, or check your account there.".into(),
            ApiErrorKind::NotFound => "Anthropic does not know this model. Choose another in the settings.".into(),
            _ => format!("Anthropic answered with an error: {}", e.to_string().chars().take(300).collect::<String>()),
        },
        CallError::Timeout(_) | CallError::Connection(_) => "Anthropic cannot be reached. Check the internet connection.".into(),
        other => format!("The answer of Claude could not be read: {other}"),
    }
}

/// The same for an answer that had begun to arrive.
fn broken(error: &StreamError) -> String {
    match error {
        StreamError::Timeout(_) | StreamError::Connection(_) => "The connection to Anthropic broke off. Try again.".into(),
        StreamError::Event(e) => format!("Anthropic could not finish the answer: {}", e.to_string().chars().take(300).collect::<String>()),
        other => format!("The answer of Claude could not be read: {other}"),
    }
}

pub(super) async fn list(model: &Model) -> Result<Vec<String>, String> {
    let page = client(model)?.models().list(ModelListParams::default()).await.map_err(|e| explain(&e))?;
    Ok(page.data.iter().map(|m| m.id.to_string()).collect())
}

impl Talk {
    pub(super) fn new(model: &Model, prompt: &str, tools: &[Tool]) -> Result<Self, String> {
        Self::with(client(model)?, &model.model, prompt, tools)
    }

    fn with(client: Client, model: &str, prompt: &str, tools: &[Tool]) -> Result<Self, String> {
        // If the safety checks of one model turn a question down by mistake,
        // another model of Anthropic answers instead.
        let mut params = MessageCreateParams::new(model, [], 16_000)
            .add_beta("server-side-fallback-2026-07-01")
            .fallbacks(BetaFallbacksParam::Default)
            .system(prompt)
            .output_config(BetaOutputConfig::new().effort(BetaEffortLevel::Medium))
            .cache_control(BetaCacheControl::ephemeral());
        for tool in tools {
            let schema = BetaToolInputSchema::try_from(Value::Object(tool.schema.clone())).map_err(|e| e.to_string())?;
            params = params.add_tool(BetaTool::new(tool.name, schema).description(tool.description).eager_input_streaming(true));
        }
        Ok(Self { client, params })
    }

    fn add(&mut self, message: impl Into<BetaMessageParam>) {
        self.params.messages.push(message.into());
    }

    pub(super) fn say(&mut self, text: String) {
        self.add(BetaMessageParam::user(text));
    }

    pub(super) fn give(&mut self, done: Vec<Done>) {
        let results: Vec<BetaContentBlockParam> = done.into_iter().map(|d| BetaToolResultBlockParam::new(d.id).content(d.text).is_error(d.failed).into()).collect();
        self.add(BetaMessageParam::user(results));
    }

    pub(super) async fn answer(&mut self, told: &mut (dyn FnMut(&str) + Send)) -> Result<Vec<Call>, String> {
        let mut stream = self.client.beta().messages().create_stream(&self.params).accumulate().await.map_err(|e| explain(&e))?;
        while let Some(event) = stream.try_next().await.map_err(|e| broken(&e))? {
            if let Some(text) = event.text_delta() {
                told(text);
            }
        }
        let mut message = stream.final_message().await.map_err(|e| broken(&e))?;
        // What came before a change of model belongs to the one that stopped.
        if let Some(at) = message.content.iter().rposition(|b| b.kind() == "fallback") {
            let mut place = 0..;
            message.content.retain(|b| place.next().is_some_and(|i| i >= at) || !matches!(b, BetaContentBlock::Thinking(_) | BetaContentBlock::RedactedThinking(_) | BetaContentBlock::ToolUse(_)));
        }
        message.content.retain(|b| !matches!(b, BetaContentBlock::Text(t) if t.text.is_empty()));
        match message.stop_reason {
            Some(BetaStopReason::ToolUse) => {
                let calls = message.tool_uses().map(|t| Call { id: t.id.clone(), name: t.name.clone(), arguments: read_arguments(&t.input.to_string()) }).collect();
                self.add(message);
                Ok(calls)
            }
            Some(BetaStopReason::EndTurn | BetaStopReason::StopSequence) => {
                if !message.content.is_empty() {
                    self.add(message);
                }
                Ok(vec![])
            }
            Some(BetaStopReason::Refusal) => Err("Claude declined to answer this. Put the question in another way, or start a new chat.".into()),
            _ => Err("The answer of Claude was cut off. Try again, or start a new chat.".into()),
        }
    }
}
