//! Services that speak like OpenAI's chat completions: LM Studio, Ollama,
//! OpenAI, Google, OpenRouter and many others.

use super::{Call, Done, Model, Provider, http::{Ask, Lost, Reply as Heard, send}, read_arguments};
use crate::Tool;
use serde_json::{Value, json};

pub(super) struct Talk {
    model: Model,
    url: String,
    tools: Vec<Value>,
    messages: Vec<Value>,
    /// Local models think long about simple things. Not all services know this setting.
    brief: bool,
}

fn lost(model: &Model, how: Lost) -> String {
    match (how, model.provider) {
        (Lost::Broken, _) => "The connection to the AI service broke off. Try again.".into(),
        (_, Provider::LmStudio) => "LM Studio does not answer. Open it, load a model, and turn on its local server.".into(),
        (_, Provider::Ollama) => "Ollama does not answer. Open it first.".into(),
        _ => "The AI service cannot be reached. Check the address and the internet connection.".into(),
    }
}

/// What went wrong, in plain words.
async fn refused(answer: Heard) -> String {
    let status = answer.status;
    let text = answer.text().await.unwrap_or_default();
    let body: Value = serde_json::from_str(&text).unwrap_or_default();
    // Google wraps it in a list.
    let body = body.get(0).unwrap_or(&body);
    let said = body["error"]["message"].as_str().or(body["error"].as_str()).unwrap_or(&text);
    explain(status, said)
}

fn explain(status: u16, said: &str) -> String {
    let small = said.to_lowercase();
    if status == 401 {
        return "The AI service did not accept the key. Check it in the settings.".into();
    }
    if status == 402 {
        return "The AI service says that your account there has too little credit. Add some, or choose another model.".into();
    }
    if status == 403 {
        return format!("The AI service refused this. Check the key and your account there. It says: {}", said.chars().take(300).collect::<String>());
    }
    if status == 429 {
        return "The AI service says that a limit was reached. Wait a little, or check your account there.".into();
    }
    if small.contains("context") && (small.contains("length") || small.contains("exceed") || small.contains("overflow") || small.contains("size") || small.contains("greater")) {
        return "The model's memory is too short for this conversation. Load it with a longer context (at least 16,000 tokens), or start a new chat.".into();
    }
    format!("The AI service answered with an error ({status}): {}", said.chars().take(300).collect::<String>())
}

pub(super) async fn list(model: &Model) -> Result<Vec<String>, String> {
    // Many of its models cannot use tools, or work only on batches of requests.
    let wanted = if model.provider == Provider::OpenRouter { "?supported_parameters=tools&endpoints=/api/v1/chat/completions" } else { "" };
    let answer = send(Ask::read(format!("{}/models{wanted}", model.address()?), &model.key, 20)).await.map_err(|e| lost(model, e))?;
    if !answer.is_good() {
        return Err(refused(answer).await);
    }
    let body: Value = answer.text().await.ok().and_then(|t| serde_json::from_str(&t).ok()).ok_or("The address answers, but not like an AI service.")?;
    let names = body["data"].as_array().into_iter().flatten().filter_map(|m| m["id"].as_str());
    // Google puts a folder in front, and services list models for other uses too.
    let other = ["embed", "whisper", "tts", "dall-e", "image", "moderation", "transcribe", "realtime", "audio"];
    let mut names: Vec<String> = names.map(|n| n.strip_prefix("models/").unwrap_or(n).to_owned()).filter(|n| !other.iter().any(|o| n.to_lowercase().contains(o))).collect();
    if model.provider == Provider::LmStudio {
        let loaded = loaded(model).await;
        names.sort_by_key(|n| !loaded.contains(n));
    }
    Ok(names)
}

/// Models that LM Studio has in memory. Only its own interface tells, and older versions may not have it.
async fn loaded(model: &Model) -> Vec<String> {
    let ask = async {
        let address = model.address().ok()?;
        let url = format!("{}/api/v0/models", address.strip_suffix("/v1")?);
        let answer = send(Ask::read(url, &model.key, 5)).await.ok()?;
        serde_json::from_str::<Value>(&answer.text().await.ok()?).ok()
    };
    let body = ask.await.unwrap_or_default();
    body["data"].as_array().into_iter().flatten().filter(|m| m["state"] == "loaded").filter_map(|m| m["id"].as_str().map(str::to_owned)).collect()
}

/// What came of a call, as the service wants it.
pub(super) fn told(done: &Done) -> Value {
    let text = if done.failed { format!("Error: {}", done.text) } else { done.text.clone() };
    json!({ "role": "tool", "tool_call_id": done.id, "content": text })
}

impl Talk {
    pub(super) fn new(model: &Model, prompt: &str, tools: &[Tool]) -> Result<Self, String> {
        let tools = tools.iter().map(|t| json!({ "type": "function", "function": { "name": t.name, "description": t.description, "parameters": t.schema } })).collect();
        Ok(Self {
            url: format!("{}/chat/completions", model.address()?), tools, messages: vec![json!({ "role": "system", "content": prompt })],
            brief: matches!(model.provider, Provider::LmStudio | Provider::Ollama), model: model.clone(),
        })
    }

    pub(super) fn say(&mut self, text: String) {
        // After a stop there was no answer. Some models want each side to speak in turn.
        if let Some(last) = self.messages.last_mut().filter(|m| m["role"] == "user") {
            last["content"] = format!("{}\n{text}", last["content"].as_str().unwrap_or_default()).into();
        } else {
            self.messages.push(json!({ "role": "user", "content": text }));
        }
    }

    /// Goes on with an earlier conversation. Calls without an answer get one, or
    /// services would refuse it.
    #[cfg(target_family = "wasm")]
    pub(super) fn restore(&mut self, messages: Vec<Value>) {
        self.messages.truncate(1);
        self.messages.extend(messages.into_iter().skip(1));
        let answered: Vec<Value> = self.messages.iter().filter(|m| m["role"] == "tool").map(|m| m["tool_call_id"].clone()).collect();
        // Only the last message with calls can lack some.
        let calls = self.messages.iter().rev().find(|m| m["role"] == "assistant").and_then(|m| m["tool_calls"].as_array()).cloned();
        for call in calls.into_iter().flatten().filter(|c| !answered.contains(&c["id"])) {
            self.messages.push(json!({ "role": "tool", "tool_call_id": call["id"], "content": "Error: this was stopped before it was done, and nothing of it was kept" }));
        }
    }

    /// All that was said, as the service gets it.
    pub(super) fn messages(&self) -> &[Value] {
        &self.messages
    }

    pub(super) fn give(&mut self, done: Vec<Done>) {
        self.messages.extend(done.iter().map(told));
    }

    pub(super) async fn answer(&mut self, told: &mut (dyn FnMut(&str) + Send)) -> Result<Vec<Call>, String> {
        let mut reply = self.listen(None, told).await?;
        if reply.is_empty() {
            // Small models sometimes think, and then forget to speak. The wish is not kept in the conversation.
            reply = self.listen(Some("[Go on: use a tool, or write your short answer to the person now.]"), told).await?;
            // It belongs to a conversation with the wish in it.
            reply.reasoning.clear();
        }
        let (message, calls) = reply.finish()?;
        self.messages.push(message);
        Ok(calls)
    }

    async fn listen(&mut self, wish: Option<&str>, told: &mut (dyn FnMut(&str) + Send)) -> Result<Reply, String> {
        let mut answer = self.ask(wish).await?;
        if self.brief && answer.status == 400 {
            self.brief = false;
            answer = self.ask(wish).await?;
        }
        if !answer.is_good() {
            return Err(refused(answer).await);
        }
        let mut reply = Reply::default();
        let mut waiting = Vec::new();
        while let Some(bytes) = answer.part().await.map_err(|e| lost(&self.model, e))? {
            waiting.extend_from_slice(&bytes);
            // Letters can be split between two parts, but lines are whole.
            while let Some(end) = waiting.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = waiting.drain(..=end).collect();
                reply.line(&String::from_utf8_lossy(&line), told)?;
            }
        }
        reply.line(&String::from_utf8_lossy(&waiting), told)?;
        Ok(reply)
    }

    async fn ask(&self, wish: Option<&str>) -> Result<Heard, String> {
        let mut body = json!({ "model": self.model.model, "messages": self.messages, "tools": self.tools, "stream": true });
        if self.brief {
            body["reasoning_effort"] = "low".into();
        }
        if let (Some(wish), Some(messages)) = (wish, body["messages"].as_array_mut()) {
            messages.push(json!({ "role": "user", "content": wish }));
        }
        let ask = Ask { url: self.url.clone(), key: self.model.key.clone(), body: Some(body.to_string()), limit: None };
        send(ask).await.map_err(|e| lost(&self.model, e))
    }
}

/// An answer that arrives in small parts.
#[derive(Default)]
struct Reply {
    text: String,
    calls: Vec<Value>,
    /// What OpenRouter tells of the model's thoughts. It wants them back unchanged.
    reasoning: Vec<Value>,
    cut: bool,
}

impl Reply {
    fn line(&mut self, line: &str, told: &mut (dyn FnMut(&str) + Send)) -> Result<(), String> {
        let Some(data) = line.trim().strip_prefix("data:").map(str::trim).filter(|d| *d != "[DONE]") else { return Ok(()) };
        let Ok(part) = serde_json::from_str::<Value>(data) else { return Ok(()) };
        if !part["error"].is_null() {
            let status = part["error"]["code"].as_u64().and_then(|c| c.try_into().ok()).unwrap_or(500);
            return Err(explain(status, part["error"]["message"].as_str().or(part["error"].as_str()).unwrap_or("no reason given")));
        }
        let choice = &part["choices"][0];
        self.cut |= choice["finish_reason"] == "length";
        if let Some(text) = choice["delta"]["content"].as_str().filter(|t| !t.is_empty()) {
            self.text += text;
            told(text);
        }
        for call in choice["delta"]["tool_calls"].as_array().into_iter().flatten() {
            self.call(call);
        }
        for thought in choice["delta"]["reasoning_details"].as_array().into_iter().flatten() {
            self.think(thought);
        }
        Ok(())
    }

    /// Adds a part of a thought to the one it goes on from.
    fn think(&mut self, part: &Value) {
        let text = match part["type"].as_str() {
            Some("reasoning.text") => "text",
            Some("reasoning.summary") => "summary",
            // Encrypted thoughts come whole.
            _ => return self.reasoning.push(part.clone()),
        };
        let Some(whole) = self.reasoning.last_mut().filter(|w| w["type"] == part["type"] && w["index"] == part["index"]) else {
            return self.reasoning.push(part.clone());
        };
        for (key, value) in part.as_object().into_iter().flatten().filter(|(_, v)| !v.is_null()) {
            whole[key.as_str()] = if key == text { format!("{}{}", whole[text].as_str().unwrap_or_default(), value.as_str().unwrap_or_default()).into() } else { value.clone() };
        }
    }

    /// Adds a part of a call. Whatever a service adds to it is kept, since
    /// some want it back.
    fn call(&mut self, part: &Value) {
        let at = match part["index"].as_u64() {
            Some(at) => at as usize,
            // Some services leave the number out, and send each call whole.
            None => self.calls.len(),
        };
        if at >= self.calls.len().max(1) + 64 {
            return;
        }
        while self.calls.len() <= at {
            self.calls.push(json!({ "type": "function", "function": { "name": "", "arguments": "" } }));
        }
        let (whole, Some(part)) = (&mut self.calls[at], part.as_object()) else { return };
        for (key, value) in part.iter().filter(|(k, v)| *k != "index" && !v.is_null()) {
            if key == "function" {
                for name in ["name", "arguments"] {
                    if let Some(more) = value[name].as_str() {
                        whole["function"][name] = format!("{}{more}", whole["function"][name].as_str().unwrap_or_default()).into();
                    }
                }
            } else {
                whole[key.as_str()] = value.clone();
            }
        }
    }

    fn is_empty(&self) -> bool {
        !self.cut && self.text.trim().is_empty() && self.calls.is_empty()
    }

    fn finish(mut self) -> Result<(Value, Vec<Call>), String> {
        if self.cut {
            return Err("The answer was cut off, because the model's memory or limit is too small. Load it with a longer context, or start a new chat.".into());
        }
        if self.is_empty() {
            return Err("The model gave an empty answer. Try again, or choose another model.".into());
        }
        let calls = self.calls.iter_mut().enumerate().map(|(i, call)| {
            if call["id"].as_str().is_none_or(str::is_empty) {
                call["id"] = format!("call_{i}").into();
            }
            let arguments = read_arguments(call["function"]["arguments"].as_str().unwrap_or_default());
            // Services refuse a conversation in which a call is not JSON.
            if arguments.is_err() || call["function"]["arguments"] == "" {
                call["function"]["arguments"] = "{}".into();
            }
            Call { id: call["id"].as_str().unwrap_or_default().into(), name: call["function"]["name"].as_str().unwrap_or_default().into(), arguments }
        }).collect();
        let mut message = json!({ "role": "assistant", "content": self.text });
        if !self.calls.is_empty() {
            message["tool_calls"] = self.calls.into();
        }
        if !self.reasoning.is_empty() {
            message["reasoning_details"] = self.reasoning.into();
        }
        Ok((message, calls))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(parts: &[Value]) -> (String, Result<(Value, Vec<Call>), String>) {
        let (mut reply, mut heard) = (Reply::default(), String::new());
        for part in parts {
            reply.line(&format!("data: {part}\n"), &mut |t| heard += t).unwrap();
        }
        reply.line("data: [DONE]", &mut |_| ()).unwrap();
        (heard, reply.finish())
    }

    fn delta(delta: Value) -> Value {
        json!({ "choices": [{ "index": 0, "delta": delta, "finish_reason": null }] })
    }

    #[test]
    fn calls_are_put_together_from_parts() {
        let (heard, reply) = read(&[
            delta(json!({ "role": "assistant", "content": "One " })), delta(json!({ "content": "moment." })),
            delta(json!({ "tool_calls": [{ "index": 0, "id": "a", "type": "function", "extra_content": { "sign": 1 }, "function": { "name": "export", "arguments": "{\"ru" } }] })),
            delta(json!({ "tool_calls": [{ "index": 0, "function": { "arguments": "n\":2}" } }] })),
            delta(json!({ "tool_calls": [{ "index": 1, "id": "b", "function": { "name": "show_zones", "arguments": "{oops" } }] })),
        ]);
        let (message, calls) = reply.unwrap();
        assert_eq!(heard, "One moment.");
        assert_eq!(calls[0], Call { id: "a".into(), name: "export".into(), arguments: Ok(json!({ "run": 2 }).as_object().unwrap().clone()) });
        assert!(calls[1].arguments.is_err());
        assert_eq!(message["tool_calls"][0]["extra_content"]["sign"], 1);
        assert_eq!(message["tool_calls"][1]["function"]["arguments"], "{}");
    }

    #[test]
    fn thoughts_go_back_as_they_came() {
        let thought = |v: Value| delta(json!({ "reasoning_details": [v] }));
        let (_, reply) = read(&[
            thought(json!({ "type": "reasoning.text", "index": 0, "text": "Two ", "signature": null })),
            thought(json!({ "type": "reasoning.text", "index": 0, "text": "zones." })), thought(json!({ "type": "reasoning.text", "index": 0, "signature": "s" })),
            thought(json!({ "type": "reasoning.encrypted", "index": 1, "data": "x" })), thought(json!({ "type": "reasoning.summary", "index": 2, "summary": "Done" })),
            delta(json!({ "content": "Two." })),
        ]);
        let message = reply.unwrap().0;
        assert_eq!(message["reasoning_details"], json!([
            { "type": "reasoning.text", "index": 0, "text": "Two zones.", "signature": "s" },
            { "type": "reasoning.encrypted", "index": 1, "data": "x" }, { "type": "reasoning.summary", "index": 2, "summary": "Done" },
        ]));
        assert!(read(&[delta(json!({ "content": "Two." }))]).1.unwrap().0.get("reasoning_details").is_none());
    }

    #[test]
    fn a_failure_in_the_middle_says_why() {
        let end = json!({ "error": { "code": 402, "message": "Insufficient credits" }, "choices": [{ "delta": { "content": "" }, "finish_reason": "error" }] });
        assert!(Reply::default().line(&format!("data: {end}"), &mut |_| ()).unwrap_err().contains("too little credit"));
        Reply::default().line(": OPENROUTER PROCESSING", &mut |_| ()).unwrap();
    }

    #[test]
    fn problems_are_told_plainly() {
        let mut end = delta(json!({ "content": "Half an ans" }));
        end["choices"][0]["finish_reason"] = "length".into();
        assert!(read(&[end]).1.unwrap_err().contains("cut off"));
        assert!(read(&[]).1.unwrap_err().contains("empty answer"));
        assert!(explain(400, "The number of tokens to keep from the initial prompt is greater than the context length").contains("memory is too short"));
        assert!(explain(401, "x").contains("key"));
    }
}
