//! Conversations with language models: Gemini, Mistral, Claude and whatever
//! speaks OpenAI's format, such as a model on this computer. Blocking.
//!
//! `policies.ai` decides who may be asked: nobody (0), any model (1) or only
//! those on this computer (2). Keys live in the keyring, never in a file. What a
//! model wants to change or run, the user has to allow.

use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::impulse::Options;
use crate::locale::text;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Format {
    OpenAi,
    Mistral,
    Gemini,
    Claude,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    /// What `/model` takes.
    pub id: String,
    pub name: String,
    pub about: String,
    model: String,
    endpoint: String,
    pub format: Format,
    /// Name of its key in the keyring.
    pub key: Option<String>,
    /// Where one gets a key.
    pub key_page: String,
}

const BUILT_IN: [(Format, &str, &str, &str, &str); 5] = [
    (
        Format::Claude,
        "claude-opus-5-6",
        "Claude Opus 5.6",
        "claude",
        "https://platform.claude.com/settings/keys",
    ),
    (
        Format::Claude,
        "claude-haiku-5-5",
        "Claude Haiku 5.5",
        "claude",
        "https://platform.claude.com/settings/keys",
    ),
    (
        Format::Gemini,
        "gemini-3-flash-preview",
        "Gemini 3 Flash",
        "gemini",
        "https://aistudio.google.com/app/apikey",
    ),
    (
        Format::Gemini,
        "gemini-2.5-flash",
        "Gemini 2.5 Flash",
        "gemini",
        "https://aistudio.google.com/app/apikey",
    ),
    (
        Format::Mistral,
        "mistral-medium-2505",
        "Mistral Medium 3",
        "mistral",
        "https://console.mistral.ai/api-keys",
    ),
];

/// A web server on this computer.
fn is_local(endpoint: &str) -> bool {
    ["http://localhost:", "http://127.0.0.1:"]
        .iter()
        .filter_map(|host| endpoint.strip_prefix(host)?.split_once('/'))
        .any(|(port, _)| port.parse::<u16>().is_ok())
}

/// The models that may be asked: the user's own first.
pub fn models(options: &Options) -> Vec<Model> {
    let policy = options.number("policies.ai") as u8;
    if policy == 0 {
        return Vec::new();
    }
    let own = options
        .value("ai.extraModels")
        .as_array()
        .into_iter()
        .flatten();
    let own = own.filter_map(|model| {
        let field = |key: &str| model[key].as_str().unwrap_or_default().to_owned();
        let endpoint = field("endpoint");
        let allowed = is_local(&endpoint) || policy == 1 && endpoint.starts_with("https://");
        let id = field("model");
        if !allowed || id.is_empty() {
            return None;
        }
        let name = field("name");
        Some(Model {
            name: if name.is_empty() { id.clone() } else { name },
            about: field("description"),
            format: match model["api_format"].as_str() {
                Some("gemini") => Format::Gemini,
                Some("mistral") => Format::Mistral,
                Some("claude" | "anthropic") => Format::Claude,
                _ => Format::OpenAi,
            },
            key: (model["requires_key"].as_bool() == Some(true)).then(|| field("key_id")),
            key_page: field("key_get_link"),
            model: id.clone(),
            id: id.replace([':', '/', ' '], "-"),
            endpoint,
        })
    });
    let built_in = BUILT_IN.iter().filter(|_| policy == 1);
    let built_in = built_in.map(|(format, model, name, key, page)| Model {
        id: (*model).into(),
        name: (*name).into(),
        about: text("Online, needs a key", "Çevrimiçi, anahtar ister").into(),
        model: (*model).into(),
        endpoint: match format {
            Format::Claude => "https://api.anthropic.com/v1/messages".into(),
            Format::Mistral => "https://api.mistral.ai/v1/chat/completions".into(),
            Format::Gemini => format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{model}:streamGenerateContent"
            ),
            Format::OpenAi => String::new(),
        },
        format: *format,
        key: Some((*key).into()),
        key_page: (*page).into(),
    });
    own.chain(built_in).collect()
}

// ---------------------------------------------------------------------------
// Keys
// ---------------------------------------------------------------------------

fn secret_tool(action: &str, id: &str) -> Command {
    let mut command = Command::new("secret-tool");
    command.arg(action);
    if action == "store" {
        command.arg(format!("--label=Kōon Shell: {id}"));
    }
    command.args(["application", "koon-shell", "model", id]);
    command
}

pub fn key(id: &str) -> Option<String> {
    let output = secret_tool("lookup", id)
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let key = String::from_utf8(output.stdout).ok()?.trim().to_owned();
    (output.status.success() && !key.is_empty()).then_some(key)
}

pub fn store_key(id: &str, key: &str) -> io::Result<()> {
    let mut store = secret_tool("store", id).stdin(Stdio::piped()).spawn()?;
    if let Some(mut input) = store.stdin.take() {
        input.write_all(key.as_bytes())?;
    }
    if store.wait()?.success() {
        return Ok(());
    }
    Err(io::Error::other("the keyring did not take the key"))
}

// ---------------------------------------------------------------------------
// What is said
// ---------------------------------------------------------------------------

/// Something the model wants done.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Call {
    pub id: String,
    pub name: String,
    pub input: Value,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    #[default]
    User,
    Model,
    /// The answer to a [`Call`].
    Tool,
    /// From the shell, for the user only.
    Note,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Turn {
    pub role: Role,
    pub text: String,
    pub thinking: String,
    pub calls: Vec<Call>,
    pub sources: Vec<(String, String)>,
    /// Name of the model.
    pub model: String,
    /// A picture or PDF that goes with it.
    pub file: Option<PathBuf>,
    /// The service paused and goes on once it is asked again.
    pub paused: bool,
    /// As the service sent it. It wants its own thoughts back unchanged, but
    /// only in the same conversation: see [`forget_origin`].
    raw: Option<(Format, Value)>,
}

impl Turn {
    pub fn user(text: &str, file: Option<PathBuf>) -> Self {
        Self {
            text: text.into(),
            file,
            ..Self::default()
        }
    }

    /// What the model called `name` says, still empty.
    pub fn by(name: &str) -> Self {
        Self {
            role: Role::Model,
            model: name.into(),
            ..Self::default()
        }
    }

    pub fn note(text: impl Into<String>) -> Self {
        Self {
            role: Role::Note,
            text: text.into(),
            ..Self::default()
        }
    }

    pub fn answer(call: Call, result: String) -> Self {
        Self {
            role: Role::Tool,
            text: result,
            calls: vec![call],
            ..Self::default()
        }
    }
}

/// To be called once something before the end of a conversation has changed:
/// what the services sent then is no longer theirs.
pub fn forget_origin(turns: &mut [Turn]) {
    for turn in turns {
        turn.raw = None;
    }
}

/// A piece of an answer.
#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    Text(String),
    Thinking(String),
    Call(Call),
    Source(String, String),
    /// Tokens so far: read and written.
    Usage(u64, u64),
}

impl Turn {
    pub fn take(&mut self, part: Part) {
        match part {
            Part::Text(text) => self.text.push_str(&text),
            Part::Thinking(text) => self.thinking.push_str(&text),
            Part::Call(call) => self.calls.push(call),
            Part::Source(title, url) => {
                if self.sources.iter().all(|(_, known)| *known != url) {
                    self.sources.push((title, url));
                }
            }
            Part::Usage(..) => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Tools
// ---------------------------------------------------------------------------

/// What the models can use, by its name in `ai.tool`.
pub const TOOLS: [&str; 3] = ["functions", "search", "none"];

fn functions() -> [(&'static str, &'static str, Value); 3] {
    let none = json!({"type": "object", "properties": {}});
    [
        (
            "get_shell_config",
            "Get the settings of the desktop shell as JSON.",
            none,
        ),
        (
            "set_shell_config",
            "Change one setting of the desktop shell. Call get_shell_config first: never guess \
             a key. The user is asked before it happens.",
            json!({
                "type": "object",
                "properties": {
                    "key": {"type": "string", "description": "For example bar.borderless"},
                    "value": {"type": "string", "description": "The value as JSON, for example true"},
                },
                "required": ["key", "value"],
            }),
        ),
        (
            "run_shell_command",
            "Run a quick command in bash and get its output. The user is asked before it \
             happens. For anything interactive, tell the user what to run instead.",
            json!({
                "type": "object",
                "properties": {"command": {"type": "string"}},
                "required": ["command"],
            }),
        ),
    ]
}

/// Whether the user has to allow it first.
pub fn needs_approval(call: &Call) -> bool {
    call.name != "get_shell_config"
}

/// What the user is asked to allow.
pub fn describe(call: &Call) -> String {
    let field = |key: &str| call.input[key].as_str().unwrap_or_default().to_owned();
    match call.name.as_str() {
        "run_shell_command" => field("command"),
        "set_shell_config" => format!("{} = {}", field("key"), field("value")),
        name => name.to_owned(),
    }
}

/// Longest output that goes back to a model.
const OUTPUT: usize = 10_000;

/// Does what the model wants. What went wrong is an answer too.
pub fn run(call: &Call, options: &Options) -> String {
    let field = |key: &str| call.input[key].as_str();
    let result = match call.name.as_str() {
        "get_shell_config" => Ok(options.all().to_string()),
        "set_shell_config" => (|| {
            let key = field("key").ok_or("no key")?;
            let value = field("value").ok_or("no value")?;
            // A word without quotes is a text.
            let value = serde_json::from_str(value).unwrap_or_else(|_| value.into());
            Options::save(key, value).map_err(|err| err.to_string())?;
            Ok("Done".to_owned())
        })(),
        "run_shell_command" => field("command")
            .ok_or("no command".to_owned())
            .and_then(|line| {
                let output = Command::new("timeout")
                    .args(["60", "bash", "-c", line])
                    .stdin(Stdio::null())
                    .output()
                    .map_err(|err| err.to_string())?;
                let mut said = String::from_utf8_lossy(&output.stdout).into_owned();
                said.push_str(&String::from_utf8_lossy(&output.stderr));
                let status = output.status.code().unwrap_or(-1);
                Ok(format!(
                    "{}\n[exit status {status}]",
                    crate::ui::truncate(&said, OUTPUT)
                ))
            }),
        _ => Err("there is no such function".into()),
    };
    result.unwrap_or_else(|err: String| format!("Error: {err}"))
}

// ---------------------------------------------------------------------------
// Requests
// ---------------------------------------------------------------------------

/// Largest file that is sent.
const LARGEST: u64 = 15 * 1024 * 1024;

fn encode(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let byte = |i: usize| u32::from(chunk.get(i).copied().unwrap_or(0));
        let word = byte(0) << 16 | byte(1) << 8 | byte(2);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(LETTERS[(word >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The kinds of files that every service takes.
pub fn file_kind(path: &Path) -> Option<&'static str> {
    let kind = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match kind.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "pdf" => "application/pdf",
        _ => return None,
    })
}

fn attachment(format: Format, path: &Path) -> Result<Value, String> {
    let name = path.display();
    let kind = file_kind(path).ok_or_else(|| {
        let only = text("only pictures and PDFs", "yalnızca resim ve PDF");
        format!("{name}: {only}")
    })?;
    let size = std::fs::metadata(path)
        .map_err(|err| format!("{name}: {err}"))?
        .len();
    if size > LARGEST {
        return Err(format!(
            "{name}: {}",
            text("larger than 15 MB", "15 MB'tan büyük")
        ));
    }
    let data = encode(&std::fs::read(path).map_err(|err| format!("{name}: {err}"))?);
    Ok(match format {
        Format::Gemini => json!({"inlineData": {"mimeType": kind, "data": data}}),
        Format::Claude => {
            let block = if kind == "application/pdf" {
                "document"
            } else {
                "image"
            };
            json!({"type": block, "source": {"type": "base64", "media_type": kind, "data": data}})
        }
        _ => json!({
            "type": "image_url",
            "image_url": {"url": format!("data:{kind};base64,{data}")},
        }),
    })
}

/// One message for the service. Claude and Gemini want the answers to all calls
/// of a turn in one message, so there may be several `turns`.
fn message(format: Format, turns: &[Turn]) -> Result<Vec<Value>, String> {
    let first = &turns[0];
    let raw = first
        .raw
        .as_ref()
        .filter(|(of, _)| *of == format)
        .map(|(_, raw)| raw.clone());
    if first.role == Role::Tool {
        let answers = turns.iter().map(|turn| {
            let call = &turn.calls[0];
            match format {
                Format::Claude => {
                    json!({"type": "tool_result", "tool_use_id": call.id, "content": turn.text})
                }
                Format::Gemini => json!({"functionResponse": {
                    "name": call.name,
                    "response": {"content": turn.text},
                }}),
                _ => json!({"role": "tool", "tool_call_id": call.id, "content": turn.text}),
            }
        });
        let answers: Vec<Value> = answers.collect();
        return Ok(match format {
            Format::Claude => vec![json!({"role": "user", "content": answers})],
            Format::Gemini => vec![json!({"role": "user", "parts": answers})],
            _ => answers,
        });
    }
    let user = first.role == Role::User;
    let mut content = Vec::new();
    if let Some(file) = &first.file {
        content.push(attachment(format, file)?);
    }
    let calls = first.calls.iter();
    Ok(vec![match format {
        Format::Gemini => {
            if !first.text.is_empty() {
                content.push(json!({"text": first.text}));
            }
            content
                .extend(calls.map(|c| json!({"functionCall": {"name": c.name, "args": c.input}})));
            let role = if user { "user" } else { "model" };
            json!({"role": role, "parts": raw.unwrap_or(Value::Array(content))})
        }
        Format::Claude => {
            if !first.text.is_empty() {
                content.push(json!({"type": "text", "text": first.text}));
            }
            content.extend(calls.map(
                |c| json!({"type": "tool_use", "id": c.id, "name": c.name, "input": c.input}),
            ));
            let role = if user { "user" } else { "assistant" };
            json!({"role": role, "content": raw.unwrap_or(Value::Array(content))})
        }
        _ if user && !content.is_empty() => {
            content.push(json!({"type": "text", "text": first.text}));
            json!({"role": "user", "content": content})
        }
        _ if user => json!({"role": "user", "content": first.text}),
        _ => {
            let mut message = json!({"role": "assistant", "content": first.text});
            if !first.calls.is_empty() {
                message["tool_calls"] = calls
                    .map(|c| {
                        json!({"id": c.id, "type": "function", "function": {
                            "name": c.name,
                            "arguments": c.input.to_string(),
                        }})
                    })
                    .collect();
            }
            message
        }
    }])
}

/// What is sent to the service.
pub fn request(
    model: &Model,
    turns: &[Turn],
    system: &str,
    temperature: f64,
    tool: &str,
) -> Result<Value, String> {
    let format = model.format;
    let told: Vec<Turn> = turns
        .iter()
        .filter(|turn| turn.role != Role::Note)
        .filter(|turn| turn.role == Role::User || !turn.text.is_empty() || !turn.calls.is_empty())
        .cloned()
        .collect();
    let mut messages = Vec::new();
    for group in told.chunk_by(|a, b| a.role == Role::Tool && b.role == Role::Tool) {
        messages.extend(message(format, group)?);
    }
    let functions = (tool == "functions").then(functions).into_iter().flatten();
    let mut body = match format {
        Format::Gemini => {
            let declared: Vec<Value> = functions
                .map(|(name, about, input)| {
                    // An object without properties is refused.
                    if input["required"].is_null() {
                        return json!({"name": name, "description": about});
                    }
                    json!({"name": name, "description": about, "parameters": input})
                })
                .collect();
            let tools = match tool {
                "functions" => json!([{"functionDeclarations": declared}]),
                "search" => json!([{"google_search": {}}]),
                _ => json!([]),
            };
            return Ok(json!({
                "contents": messages,
                "systemInstruction": {"parts": [{"text": system}]},
                "generationConfig": {"temperature": temperature},
                "tools": tools,
            }));
        }
        Format::Claude => {
            let mut tools: Vec<Value> = functions
                .map(|(name, about, input)| {
                    json!({
                        "name": name,
                        "description": about,
                        "input_schema": input,
                        "eager_input_streaming": true,
                    })
                })
                .collect();
            if tool == "search" {
                tools.push(json!({"type": "web_search_20260318", "name": "web_search"}));
            }
            // These models take no temperature.
            let mut body = json!({
                "model": model.model,
                "max_tokens": 64000,
                "stream": true,
                "system": system,
                "messages": messages,
                "thinking": {"type": "adaptive", "display": "summarized"},
                "output_config": {"effort": "medium"},
                "tools": tools,
            });
            if model.model.contains("opus") {
                body["fallbacks"] = "default".into();
            }
            return Ok(body);
        }
        _ => {
            messages.insert(0, json!({"role": "system", "content": system}));
            json!({
                "model": model.model,
                "messages": messages,
                "temperature": temperature,
                "stream": true,
            })
        }
    };
    let tools: Vec<Value> = functions
        .map(|(name, about, input)| {
            json!({"type": "function", "function": {
                "name": name,
                "description": about,
                "parameters": input,
            }})
        })
        .collect();
    if !tools.is_empty() {
        body["tools"] = tools.into();
    }
    if format == Format::OpenAi {
        body["stream_options"] = json!({"include_usage": true});
    }
    Ok(body)
}

// ---------------------------------------------------------------------------
// Answers
// ---------------------------------------------------------------------------

/// Puts the pieces of an answer together.
struct Reader {
    format: Format,
    /// As it is sent back later.
    blocks: Vec<Value>,
    /// Input of the calls that is not complete yet, by block.
    inputs: Vec<String>,
    read: u64,
    /// Why it ended.
    end: String,
}

impl Reader {
    fn new(format: Format) -> Self {
        Self {
            format,
            blocks: Vec::new(),
            inputs: Vec::new(),
            read: 0,
            end: String::new(),
        }
    }

    fn block(&mut self, index: usize) -> (&mut Value, &mut String) {
        // Whoever counts further than this is not serious.
        let index = index.min(999);
        while self.blocks.len() <= index {
            self.blocks.push(Value::Null);
            self.inputs.push(String::new());
        }
        (&mut self.blocks[index], &mut self.inputs[index])
    }

    /// One `data:` line.
    fn data(&mut self, data: &str) -> Result<Vec<Part>, String> {
        let Ok(data) = serde_json::from_str::<Value>(data) else {
            return Ok(Vec::new());
        };
        if let Some(message) = data["error"]["message"].as_str() {
            return Err(message.to_owned());
        }
        Ok(match self.format {
            Format::Claude => self.claude(&data),
            Format::Gemini => self.gemini(&data),
            _ => self.open_ai(&data),
        })
    }

    fn claude(&mut self, data: &Value) -> Vec<Part> {
        let index = data["index"].as_u64().unwrap_or(0) as usize;
        let mut parts = Vec::new();
        let append = |block: &mut Value, key: &str, more: &str| {
            let old = block[key].as_str().unwrap_or_default();
            block[key] = format!("{old}{more}").into();
        };
        match data["type"].as_str().unwrap_or_default() {
            "message_start" => {
                self.read = data["message"]["usage"]["input_tokens"]
                    .as_u64()
                    .unwrap_or(0);
            }
            "content_block_start" => {
                let start = data["content_block"].clone();
                if let Some(found) = start["content"].as_array() {
                    for page in found {
                        if let (Some(title), Some(url)) =
                            (page["title"].as_str(), page["url"].as_str())
                        {
                            parts.push(Part::Source(title.into(), url.into()));
                        }
                    }
                }
                *self.block(index).0 = start;
            }
            "content_block_delta" => {
                let delta = &data["delta"];
                let (block, input) = self.block(index);
                if let Some(text) = delta["text"].as_str() {
                    append(block, "text", text);
                    parts.push(Part::Text(text.into()));
                } else if let Some(text) = delta["thinking"].as_str() {
                    append(block, "thinking", text);
                    parts.push(Part::Thinking(text.into()));
                } else if let Some(signature) = delta["signature"].as_str() {
                    append(block, "signature", signature);
                } else if let Some(json) = delta["partial_json"].as_str() {
                    input.push_str(json);
                } else if !delta["citation"].is_null() {
                    if !block["citations"].is_array() {
                        block["citations"] = json!([]);
                    }
                    if let Some(list) = block["citations"].as_array_mut() {
                        list.push(delta["citation"].clone());
                    }
                }
            }
            "content_block_stop" => {
                let (block, input) = self.block(index);
                if !input.is_empty() {
                    block["input"] = serde_json::from_str(input).unwrap_or(json!({}));
                }
            }
            "message_delta" => {
                if let Some(reason) = data["delta"]["stop_reason"].as_str() {
                    self.end = reason.to_owned();
                }
                let written = data["usage"]["output_tokens"].as_u64().unwrap_or(0);
                parts.push(Part::Usage(self.read, written));
            }
            _ => {}
        }
        parts
    }

    fn gemini(&mut self, data: &Value) -> Vec<Part> {
        let mut parts = Vec::new();
        let candidate = &data["candidates"][0];
        for part in candidate["content"]["parts"]
            .as_array()
            .into_iter()
            .flatten()
        {
            self.blocks.push(part.clone());
            if let Some(text) = part["text"].as_str() {
                parts.push(if part["thought"].as_bool() == Some(true) {
                    Part::Thinking(text.into())
                } else {
                    Part::Text(text.into())
                });
            }
            let call = &part["functionCall"];
            if let Some(name) = call["name"].as_str() {
                parts.push(Part::Call(Call {
                    id: format!("call-{}", self.blocks.len()),
                    name: name.into(),
                    input: call["args"].clone(),
                }));
            }
        }
        let found = candidate["groundingMetadata"]["groundingChunks"].as_array();
        for page in found.into_iter().flatten() {
            let page = &page["web"];
            if let (Some(title), Some(url)) = (page["title"].as_str(), page["uri"].as_str()) {
                parts.push(Part::Source(title.into(), url.into()));
            }
        }
        if let Some(reason) = candidate["finishReason"].as_str() {
            self.end = reason.to_owned();
        }
        let usage = &data["usageMetadata"];
        if let Some(read) = usage["promptTokenCount"].as_u64() {
            let written = usage["candidatesTokenCount"].as_u64().unwrap_or(0);
            parts.push(Part::Usage(read, written));
        }
        parts
    }

    fn open_ai(&mut self, data: &Value) -> Vec<Part> {
        let mut parts = Vec::new();
        let choice = &data["choices"][0];
        let delta = &choice["delta"];
        let mut add = |part: Part| {
            if !matches!(&part, Part::Text(text) | Part::Thinking(text) if text.is_empty()) {
                parts.push(part);
            }
        };
        for key in ["reasoning_content", "reasoning"] {
            if let Some(text) = delta[key].as_str() {
                add(Part::Thinking(text.into()));
            }
        }
        if let Some(text) = delta["content"].as_str() {
            add(Part::Text(text.into()));
        }
        // Mistral's way to think.
        for piece in delta["content"].as_array().into_iter().flatten() {
            if let Some(text) = piece["text"].as_str() {
                add(Part::Text(text.into()));
            }
            for thought in piece["thinking"].as_array().into_iter().flatten() {
                add(Part::Thinking(
                    thought["text"].as_str().unwrap_or_default().into(),
                ));
            }
        }
        for call in delta["tool_calls"].as_array().into_iter().flatten() {
            let (block, input) = self.block(call["index"].as_u64().unwrap_or(0) as usize);
            for (key, value) in [("id", &call["id"]), ("name", &call["function"]["name"])] {
                if value.as_str().is_some_and(|value| !value.is_empty()) {
                    block[key] = value.clone();
                }
            }
            input.push_str(call["function"]["arguments"].as_str().unwrap_or_default());
        }
        if let Some(reason) = choice["finish_reason"].as_str() {
            self.end = reason.to_owned();
        }
        if let Some(read) = data["usage"]["prompt_tokens"].as_u64() {
            let written = data["usage"]["completion_tokens"].as_u64().unwrap_or(0);
            parts.push(Part::Usage(read, written));
        }
        parts
    }

    /// The calls that are known only at the end, and what is sent back later.
    fn finish(mut self) -> Result<(Vec<Part>, Value), String> {
        let mut parts = Vec::new();
        match self.format {
            Format::Gemini => {}
            Format::Claude => {
                match self.end.as_str() {
                    "refusal" => {
                        let refused = "The model declined to answer";
                        return Err(text(refused, "Model yanıtlamayı reddetti").into());
                    }
                    "max_tokens" => {
                        let long = "The answer was too long and ends here";
                        return Err(text(long, "Yanıt çok uzundu ve burada kesildi").into());
                    }
                    _ => {}
                }
                self.blocks.retain(|block| !block.is_null());
                let calls = self.blocks.iter().filter(|b| b["type"] == "tool_use");
                let calls = calls.filter(|_| self.end == "tool_use");
                parts.extend(calls.map(|block| {
                    Part::Call(Call {
                        id: block["id"].as_str().unwrap_or_default().into(),
                        name: block["name"].as_str().unwrap_or_default().into(),
                        input: block["input"].clone(),
                    })
                }));
            }
            _ => {
                let calls = self.blocks.iter().zip(&self.inputs);
                let calls = calls.filter(|(block, _)| block["name"].is_string());
                parts.extend(calls.map(|(block, input)| {
                    Part::Call(Call {
                        id: block["id"].as_str().unwrap_or_default().into(),
                        name: block["name"].as_str().unwrap_or_default().into(),
                        input: serde_json::from_str(input).unwrap_or(json!({})),
                    })
                }));
            }
        }
        Ok((parts, Value::Array(self.blocks)))
    }
}

/// Asks the model and hands every piece of the answer to `heard` as it comes,
/// until that returns false. The turn it returns is the whole answer.
pub fn ask(
    model: &Model,
    body: &Value,
    mut heard: impl FnMut(Part) -> bool,
) -> Result<Turn, String> {
    let key = match &model.key {
        Some(id) => Some(key(id).ok_or_else(|| {
            let none = text(
                "No key for this model. Set it with",
                "Bu modelin anahtarı yok. Şununla ekle:",
            );
            format!("{none} /key …\n{}", model.key_page)
        })?),
        None => None,
    };
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(180)))
        .timeout_recv_body(Some(Duration::from_secs(900)))
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .into();
    let endpoint = match model.format {
        Format::Gemini => format!("{}?alt=sse", model.endpoint),
        _ => model.endpoint.clone(),
    };
    let mut request = agent
        .post(&endpoint)
        .header("Content-Type", "application/json");
    if model.format == Format::Claude {
        request = request.header("anthropic-version", "2026-10-21");
        if !body["fallbacks"].is_null() {
            request = request.header("anthropic-beta", "server-side-fallback-2026-07-01");
        }
    }
    if let Some(key) = &key {
        request = match model.format {
            Format::Claude => request.header("x-api-key", key),
            Format::Gemini => request.header("x-goog-api-key", key),
            _ => request.header("Authorization", format!("Bearer {key}")),
        };
    }
    let mut response = request
        .send(body.to_string())
        .map_err(|err| err.to_string())?;
    if !response.status().is_success() {
        let status = response.status().as_u16();
        let said = response
            .body_mut()
            .with_config()
            .limit(65536)
            .read_to_string();
        let said = said.unwrap_or_default();
        let json: Value = serde_json::from_str(&said).unwrap_or_default();
        // Gemini answers with a list.
        let error = if json.is_array() { &json[0] } else { &json };
        let error = [
            &error["error"]["message"],
            &error["message"],
            &error["detail"],
        ]
        .iter()
        .find_map(|error| error.as_str().map(str::to_owned));
        return Err(format!(
            "{status}: {}",
            error.unwrap_or(crate::ui::truncate(&said, 300))
        ));
    }
    let mut turn = Turn::by(&model.name);
    let mut reader = Reader::new(model.format);
    let body = response
        .body_mut()
        .with_config()
        .limit(64 * 1024 * 1024)
        .reader();
    for line in BufReader::new(body).lines() {
        let line = line.map_err(|err| err.to_string())?;
        let Some(data) = line.strip_prefix("data:").map(str::trim) else {
            continue;
        };
        if data == "[DONE]" {
            break;
        }
        for part in reader.data(data)? {
            turn.take(part.clone());
            if !heard(part) {
                return Ok(turn);
            }
        }
    }
    turn.paused = reader.end == "pause_turn";
    let (calls, raw) = reader.finish()?;
    for call in calls {
        turn.take(call);
    }
    turn.raw = Some((model.format, raw));
    Ok(turn)
}

// ---------------------------------------------------------------------------
// Saved conversations and prompts
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub model: String,
    pub temperature: f64,
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            model: String::new(),
            temperature: 0.5,
        }
    }
}

fn choice_path() -> PathBuf {
    crate::history::state_home().join("koon-shell/ai.json")
}

impl Choice {
    pub fn load() -> Self {
        let file = std::fs::read(choice_path()).unwrap_or_default();
        serde_json::from_slice(&file).unwrap_or_default()
    }

    pub fn save(&self) -> io::Result<()> {
        write(&choice_path(), &serde_json::to_vec(self)?)
    }
}

/// For the user's eyes only.
fn write(path: &Path, text: &[u8]) -> io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    if let Some(folder) = path.parent() {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder)?;
    }
    let part = path.with_extension("part");
    let mut options = std::fs::OpenOptions::new();
    let mut file = options
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .open(&part)?;
    file.write_all(text)?;
    std::fs::rename(part, path)
}

/// The conversation there was last, saved by itself.
pub const LAST: &str = "last";

fn chats() -> PathBuf {
    crate::history::state_home().join("koon-shell/chats")
}

fn chat_path(name: &str) -> PathBuf {
    let name: String = name
        .trim()
        .chars()
        .map(|c| if c == '/' || c.is_control() { '-' } else { c })
        .take(80)
        .collect();
    chats().join(format!("{}.json", name.trim_start_matches('.')))
}

pub fn save_chat(name: &str, turns: &[Turn]) -> io::Result<()> {
    write(&chat_path(name), &serde_json::to_vec(turns)?)
}

pub fn load_chat(name: &str) -> io::Result<Vec<Turn>> {
    Ok(serde_json::from_slice(&std::fs::read(chat_path(name))?)?)
}

fn names(folder: &Path, kinds: &[&str]) -> Vec<String> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut names: Vec<String> = files
        .map(|file| file.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|kind| kinds.iter().any(|k| kind == *k))
        })
        .filter_map(|path| Some(path.file_stem()?.to_str()?.to_owned()))
        .collect();
    names.sort();
    names
}

pub fn chat_names() -> Vec<String> {
    names(&chats(), &["json"])
        .into_iter()
        .filter(|name| name != LAST)
        .collect()
}

/// `~/.config/koon/prompts/*.md`
fn prompts() -> PathBuf {
    crate::config::user_path().with_file_name("prompts")
}

pub fn prompt_names() -> Vec<String> {
    names(&prompts(), &["md", "txt"])
}

pub fn prompt(name: &str) -> io::Result<String> {
    let name = name.replace('/', "-");
    let path = |kind: &str| prompts().join(format!("{name}.{kind}"));
    std::fs::read_to_string(path("md")).or_else(|_| std::fs::read_to_string(path("txt")))
}

/// Fills in what a prompt may ask for.
pub fn fill_in(prompt: &str, window: &str) -> String {
    let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let name = release
        .lines()
        .find_map(|line| line.strip_prefix("PRETTY_NAME="));
    let now = chrono::Local::now()
        .format("%H:%M, %A %-d %B %Y")
        .to_string();
    prompt
        .replace(
            "{DISTRO}",
            name.map_or("Linux", |name| name.trim_matches('"')),
        )
        .replace("{DATETIME}", &now)
        .replace("{WINDOWCLASS}", window)
        .replace("{DE}", "Kōon Shell (Hyprland, Wayland)")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(policy: u8) -> Options {
        let own = json!([
            {"name": "Llama", "model": "llama3:8b", "endpoint": "http://localhost:11434/v1/chat/completions"},
            {"model": "x", "endpoint": "https://example.org/v1/chat/completions", "requires_key": true, "key_id": "x"},
            {"model": "y", "endpoint": "http://example.org/v1/chat/completions"},
        ]);
        let options = Options::default().with("policies.ai", policy.into());
        options.with("ai.extraModels", own)
    }

    fn model(format: Format) -> Model {
        let models = models(&options(1));
        models
            .into_iter()
            .find(|model| model.format == format)
            .unwrap()
    }

    fn read(format: Format, lines: &[Value]) -> (Turn, Value) {
        let mut reader = Reader::new(format);
        let mut turn = Turn::default();
        for line in lines {
            for part in reader.data(&line.to_string()).unwrap() {
                turn.take(part);
            }
        }
        let (calls, raw) = reader.finish().unwrap();
        for call in calls {
            turn.take(call);
        }
        (turn, raw)
    }

    #[test]
    fn the_policy_decides_who_is_asked() {
        assert!(models(&options(0)).is_empty());
        let local: Vec<String> = models(&options(2)).into_iter().map(|m| m.id).collect();
        assert_eq!(local, ["llama3-8b"]);
        let all = models(&options(1));
        assert_eq!(all.len(), 2 + BUILT_IN.len());
        // Nothing goes over the net unencrypted.
        assert!(all.iter().all(|m| m.id != "y"));
        assert!(!is_local("http://localhost:80.example.org/"));
    }

    #[test]
    fn bytes_are_encoded() {
        assert_eq!(encode(b"Man"), "TWFu");
        assert_eq!(encode(b"Ma"), "TWE=");
        assert_eq!(encode(b"M"), "TQ==");
    }

    #[test]
    fn claude_gets_its_thoughts_back() {
        let block = |i: u8, block: Value| json!({"type": "content_block_start", "index": i, "content_block": block});
        let delta = |i: u8, delta: Value| json!({"type": "content_block_delta", "index": i, "delta": delta});
        let stop = |i: u8| json!({"type": "content_block_stop", "index": i});
        let (turn, raw) = read(
            Format::Claude,
            &[
                json!({"type": "message_start", "message": {"usage": {"input_tokens": 9}}}),
                block(0, json!({"type": "thinking", "thinking": ""})),
                delta(0, json!({"type": "thinking_delta", "thinking": "Hm"})),
                delta(0, json!({"type": "signature_delta", "signature": "abc"})),
                stop(0),
                block(1, json!({"type": "text", "text": ""})),
                delta(1, json!({"type": "text_delta", "text": "Let me "})),
                delta(1, json!({"type": "text_delta", "text": "look."})),
                stop(1),
                block(
                    2,
                    json!({"type": "tool_use", "id": "t1", "name": "run_shell_command", "input": {}}),
                ),
                delta(
                    2,
                    json!({"type": "input_json_delta", "partial_json": "{\"command\""}),
                ),
                delta(
                    2,
                    json!({"type": "input_json_delta", "partial_json": ": \"ls\"}"}),
                ),
                stop(2),
                json!({"type": "message_delta", "delta": {"stop_reason": "tool_use"}, "usage": {"output_tokens": 5}}),
            ],
        );
        assert_eq!(
            (turn.text.as_str(), turn.thinking.as_str()),
            ("Let me look.", "Hm")
        );
        assert_eq!(describe(&turn.calls[0]), "ls");
        assert!(needs_approval(&turn.calls[0]));
        let call = turn.calls[0].clone();
        let mut turns = vec![Turn::user("What is here?", None), turn];
        turns[1].role = Role::Model;
        turns[1].raw = Some((Format::Claude, raw));
        turns.push(Turn::note("not for the model"));
        turns.push(Turn::answer(call, "file".into()));
        let body = request(&model(Format::Claude), &turns, "Be brief", 0.5, "functions").unwrap();
        assert_eq!(body["messages"].as_array().unwrap().len(), 3);
        assert_eq!(body["messages"][1]["content"][0]["signature"], "abc");
        assert_eq!(body["messages"][2]["content"][0]["tool_use_id"], "t1");
        assert!(body["temperature"].is_null());
        forget_origin(&mut turns);
        let body = request(&model(Format::Claude), &turns, "Be brief", 0.5, "functions").unwrap();
        assert_eq!(body["messages"][1]["content"][0]["type"], "text");
        assert_eq!(body["messages"][1]["content"][1]["input"]["command"], "ls");
    }

    #[test]
    fn calls_are_not_made_when_the_answer_was_cut() {
        let mut reader = Reader::new(Format::Claude);
        reader.end = "max_tokens".into();
        assert!(reader.finish().is_err());
    }

    #[test]
    fn gemini_and_the_others_are_understood() {
        let (turn, _) = read(
            Format::Gemini,
            &[json!({
                "candidates": [{
                    "content": {"parts": [{"text": "Hi"}, {"functionCall": {"name": "get_shell_config", "args": {}}}]},
                    "groundingMetadata": {"groundingChunks": [{"web": {"title": "Page", "uri": "https://a.example"}}]},
                }],
            })],
        );
        assert_eq!(
            (turn.text.as_str(), turn.calls.len(), turn.sources.len()),
            ("Hi", 1, 1)
        );
        let chunk = |delta: Value| json!({"choices": [{"delta": delta}]});
        let (turn, _) = read(
            Format::OpenAi,
            &[
                chunk(json!({"reasoning_content": "Hm"})),
                chunk(json!({"content": "Hello"})),
                chunk(
                    json!({"tool_calls": [{"index": 0, "id": "a", "function": {"name": "set_shell_config", "arguments": "{\"key\": \"bar"}}]}),
                ),
                chunk(
                    json!({"tool_calls": [{"index": 0, "function": {"arguments": ".bottom\", \"value\": \"true\"}"}}]}),
                ),
            ],
        );
        assert_eq!(
            (turn.text.as_str(), turn.thinking.as_str()),
            ("Hello", "Hm")
        );
        assert_eq!(describe(&turn.calls[0]), "bar.bottom = true");
        let mut turns = vec![Turn::user("Hi", None), turn];
        turns[1].role = Role::Model;
        let body = request(&model(Format::OpenAi), &turns, "Be brief", 0.5, "functions").unwrap();
        assert_eq!(body["messages"][2]["tool_calls"][0]["id"], "a");
        assert_eq!(body["messages"][0]["role"], "system");
    }

    #[test]
    fn errors_of_the_service_are_told() {
        let mut reader = Reader::new(Format::OpenAi);
        let error = json!({"error": {"message": "too many requests"}}).to_string();
        assert_eq!(reader.data(&error), Err("too many requests".into()));
    }
}
