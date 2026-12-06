use crate::store::*;
use serde_json::{json, Value};
use std::time::Duration;
const OLLAMA: &str = "http://127.0.0.1:11434";
#[cfg(test)]
thread_local! { pub(crate) static OLLAMA_TEST_PORT: std::cell::Cell<Option<u16>> = const {std::cell::Cell::new(None)}; }
const IMPERIUS: &str = "http://127.0.0.1:43111";
const STUDIO: &str = "http://127.0.0.1:1234";
const MLX: &str = "http://127.0.0.1:8080";
fn agent(t: u64) -> &'static ureq::Agent {
    static DISCOVER: std::sync::LazyLock<ureq::Agent> = std::sync::LazyLock::new(|| {
        ureq::AgentBuilder::new()
            .redirects(0)
            .try_proxy_from_env(false)
            .timeout_connect(Duration::from_millis(850))
            .timeout_read(Duration::from_secs(3))
            .build()
    });
    static INFER: std::sync::LazyLock<ureq::Agent> = std::sync::LazyLock::new(|| {
        ureq::AgentBuilder::new()
            .redirects(0)
            .try_proxy_from_env(false)
            .timeout_connect(Duration::from_millis(850))
            .timeout_read(Duration::from_secs(120))
            .build()
    });
    if t <= 5 { &DISCOVER } else { &INFER }
}
fn local_name(name: &str) -> bool {
    !name.is_empty() && !name.contains(":cloud") && !name.ends_with("-cloud")
}

pub(crate) fn on_device(model: &Value) -> bool {
    matches!(model["runtime"].as_str(), Some("Beside" | "Imperius" | "Ollama" | "LM Studio" | "MLX"))
        && model["name"].as_str().is_some_and(local_name)
        && !model["remote_host"].is_string() && !model["remote_model"].is_string()
}

pub fn inventory() -> Vec<Value> {
    let mut out = vec![];
    for (kind, base, url, field, name) in [
        ("Imperius", IMPERIUS, "/v1/models", "data", "id"),
        ("Ollama", OLLAMA, "/api/tags", "models", "name"),
        ("LM Studio", STUDIO, "/v1/models", "data", "id"),
        ("MLX", MLX, "/v1/models", "data", "id"),
    ] {
        if let Ok(resp) = agent(2).get(&format!("{base}{url}")).call() {
            if let Ok(v) = resp.into_json::<Value>() {
                for m in v[field].as_array().into_iter().flatten() {
                    if let Some(n) = m[name].as_str() {
                        if local_name(n) && !m["remote_host"].is_string() && !m["remote_model"].is_string() {
                            out.push(json!({"runtime":kind,"name":n,"bytes":m["size"].as_u64().unwrap_or(0)}))
                        }
                    }
                }
            }
        }
    }
    out.sort_by_key(|v| v["bytes"].as_u64().unwrap_or(0));
    out
}
pub fn infer(config: &Value, system: &str, input: &str, limit: u32) -> Res<String> {
    infer_with(config, system, input, limit, None)
}
pub fn infer_with(
    config: &Value,
    system: &str,
    input: &str,
    limit: u32,
    schema: Option<&Value>,
) -> Res<String> {
    infer_reply(config, system, input, limit, schema, None)
}
pub fn infer_reply(
    config: &Value,
    system: &str,
    input: &str,
    limit: u32,
    schema: Option<&Value>,
    sink: Option<&mut dyn FnMut(&str)>,
) -> Res<String> {
    infer_messages(config, system, &[], input, limit, schema, sink)
}

pub(crate) fn infer_messages(
    config: &Value,
    system: &str,
    turns: &[crate::brain::ChatTurn],
    input: &str,
    limit: u32,
    schema: Option<&Value>,
    sink: Option<&mut dyn FnMut(&str)>,
) -> Res<String> {
    let name = config["name"]
        .as_str()
        .ok_or("Choose a local model first.")?;
    if crate::bundled::is_inkling(config) && schema.is_none() && turns.is_empty() {
        return crate::bundled::inkling_reply(config, system, input, limit, None, sink);
    } else if crate::bundled::is_inkling(config) {
        if schema.is_some() {
            return crate::bundled::inkling_reply(config, system, input, limit, schema, sink);
        }
        let fields = serde_json::from_str(input).unwrap_or_else(|_| json!(input));
        let mut discard = |_: &str| {};
        return crate::bundled::inkling_chat(
            config,
            system,
            turns,
            &fields,
            limit,
            crate::brain::ThinkingEffort::Fast,
            sink.unwrap_or(&mut discard),
        );
    }
    let mut messages = vec![json!({"role":"system","content":system})];
    for turn in turns {
        messages.push(json!({"role":"user","content":turn.user}));
        messages.push(json!({"role":"assistant","content":turn.assistant}));
    }
    messages.push(json!({"role":"user","content":input}));
    if config["runtime"] == "Beside" {
        return crate::bundled::infer(config, json!(messages), limit, schema, sink);
    }
    #[cfg(test)]
    let ollama = OLLAMA_TEST_PORT.get().map_or_else(|| OLLAMA.to_owned(), |port| format!("http://127.0.0.1:{port}"));
    #[cfg(not(test))]
    let ollama = OLLAMA;
    let (url, mut body) = match config["runtime"].as_str() {
        Some("Imperius") => (
            format!("{IMPERIUS}/v1/chat/completions"),
            json!({"model":name,"messages":messages,"temperature":0,"max_tokens":limit}),
        ),
        Some("Ollama") => (
            format!("{ollama}/api/chat"),
            json!({"model":name,"stream":false,"think":false,"keep_alive":"15m","messages":messages,"options":{"temperature":0,"num_predict":limit,"num_ctx":16384}}),
        ),
        Some("LM Studio") => (
            format!("{STUDIO}/v1/chat/completions"),
            json!({"model":name,"messages":messages,"temperature":0,"max_tokens":limit}),
        ),
        Some("MLX") => (
            format!("{MLX}/v1/chat/completions"),
            json!({"model":name,"messages":messages,"temperature":0,"max_tokens":limit}),
        ),
        _ => return Err("That local runtime is unavailable.".into()),
    };
    if let Some(schema) = schema {
        if config["runtime"] == "Ollama" {
            body["format"] = schema.clone()
        } else {
            body["response_format"] = json!({"type":"json_schema","json_schema":{"name":"result","strict":true,"schema":schema}})
        }
    }
    body["stream"] = json!(sink.is_some());
    let response = agent(120)
        .post(&url)
        .send_json(body)
        .map_err(|e| format!("Local model unavailable: {e}"))?;
    if let Some(sink) = sink {
        return consume_chat(
            response.into_reader(),
            config["runtime"] == "Ollama",
            limit,
            sink,
        );
    }
    let v: Value = response.into_json().msg()?;
    let reply = v
        .pointer("/message/content")
        .or_else(|| v.pointer("/choices/0/message/content"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if reply.is_empty() {
        Err("The local model returned an empty answer.".into())
    } else {
        Ok(reply.to_owned())
    }
}
pub fn start_ollama() -> Res<()> {
    let binary = [
        "/Applications/Ollama.app/Contents/Resources/ollama",
        "/opt/homebrew/bin/ollama",
        "/usr/local/bin/ollama",
    ]
    .into_iter()
    .find(|s| std::path::Path::new(s).exists())
    .ok_or("Install Ollama or start LM Studio's local server, then refresh.")?;
    std::process::Command::new(binary)
        .arg("serve")
        .env("OLLAMA_HOST", "127.0.0.1:11434")
        .env("OLLAMA_NO_CLOUD", "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .msg()?;
    Ok(())
}

pub fn consume_chat(
    reader: impl std::io::Read,
    ollama: bool,
    limit: u32,
    sink: &mut dyn FnMut(&str),
) -> Res<String> {
    match consume_chat_tools(reader, ollama, limit, sink)? {
        crate::brain::InferOutcome::Text(text) => Ok(text),
        crate::brain::InferOutcome::ToolCalls { text, .. } if !text.trim().is_empty() => {
            Ok(text.trim().to_owned())
        }
        crate::brain::InferOutcome::ToolCalls { .. } => {
            Err("The model returned a tool request without an answer.".into())
        }
    }
}

pub(crate) fn consume_chat_tools(
    reader: impl std::io::Read,
    ollama: bool,
    limit: u32,
    sink: &mut dyn FnMut(&str),
) -> Res<crate::brain::InferOutcome> {
    use std::collections::BTreeMap;
    use std::io::{BufRead, BufReader};
    let mut answer = String::new();
    let mut complete = false;
    let mut tool_acc: BTreeMap<usize, (String, String, String)> = BTreeMap::new();
    for line in BufReader::new(reader.take(2_097_152)).lines() {
        if crate::brain::turn_cancelled() {
            return Err("Cancelled.".into());
        }
        let line = line.msg()?;
        let raw = if ollama {
            line.as_str()
        } else if let Some(data) = line.strip_prefix("data:") {
            data.trim()
        } else {
            continue;
        };
        if raw.is_empty() {
            continue;
        }
        if raw == "[DONE]" {
            complete = true;
            break;
        }
        let event: Value =
            serde_json::from_str(raw).map_err(|_| "The model returned an unreadable response.")?;
        if !event["error"].is_null() {
            return Err("The model stopped before finishing.".into());
        }
        if !ollama {
            if let Some(tcs) = event.pointer("/choices/0/delta/tool_calls").and_then(Value::as_array) {
                for tc in tcs {
                    let idx = tc["index"].as_u64().unwrap_or(0) as usize;
                    let entry = tool_acc.entry(idx).or_insert_with(|| {
                        (format!("call_{idx}"), String::new(), String::new())
                    });
                    if let Some(id) = tc["id"].as_str().filter(|s| !s.is_empty()) {
                        entry.0 = id.to_owned();
                    }
                    if let Some(name) = tc.pointer("/function/name").and_then(Value::as_str) {
                        entry.1.push_str(name);
                    }
                    if let Some(args) = tc.pointer("/function/arguments").and_then(Value::as_str) {
                        entry.2.push_str(args);
                    }
                }
            }
        }
        let delta = if ollama {
            event.pointer("/message/content")
        } else {
            event.pointer("/choices/0/delta/content")
        }
        .and_then(Value::as_str)
        .unwrap_or("");
        if answer.len() + delta.len() > limit as usize * 16 {
            return Err("The answer exceeded the notebook limit.".into());
        }
        if !delta.is_empty() {
            answer.push_str(delta);
            sink(delta);
        }
        if ollama && event["done"] == true {
            complete = true;
            break;
        }
        if !ollama
            && matches!(
                event.pointer("/choices/0/finish_reason").and_then(Value::as_str),
                Some("stop" | "tool_calls" | "length")
            )
        {
            complete = true;
        }
    }
    if complete && !tool_acc.is_empty() {
        let calls = tool_acc
            .into_values()
            .filter(|(_, name, _)| !name.is_empty())
            .map(|(id, name, args)| crate::brain::NativeToolCall {
                id,
                name,
                arguments: serde_json::from_str(&args).unwrap_or_else(|_| json!({})),
            })
            .collect::<Vec<_>>();
        if !calls.is_empty() {
            return Ok(crate::brain::InferOutcome::ToolCalls {
                text: answer.trim().to_owned(),
                calls,
            });
        }
    }
    if complete && !answer.trim().is_empty() {
        Ok(crate::brain::InferOutcome::Text(answer.trim().to_owned()))
    } else {
        Err("The model stopped before finishing. Try again.".into())
    }
}

#[cfg(test)]
mod streaming {
    use super::*;
    #[test]
    fn both_local_protocols_deliver_fragments_and_reject_disconnects() {
        for (ollama,body,end) in [
            (true,"{\"message\":{\"content\":\"One\"},\"done\":false}\n{\"message\":{\"content\":\" two\"},\"done\":false}\n","{\"done\":true}\n"),
            (false,"data: {\"choices\":[{\"delta\":{\"content\":\"One\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\" two\"}}]}\n\n","data: [DONE]\n\n")
        ]{
            let mut pieces=vec![];
            assert!(consume_chat(body.as_bytes(),ollama,40,&mut |_|{}).is_err());
            assert_eq!(consume_chat(format!("{body}{end}").as_bytes(),ollama,40,&mut |d|pieces.push(d.to_owned())).unwrap(),"One two");
            assert_eq!(pieces,["One"," two"]);
        }
        // OpenAI-compatible servers that close with finish_reason (without [DONE]) still succeed,
        // while inline error payloads and overlong replies fail cleanly.
        let finish_only = "data: {\"choices\":[{\"delta\":{\"content\":\"Done\"},\"finish_reason\":\"stop\"}]}\n\n";
        assert_eq!(consume_chat(finish_only.as_bytes(), false, 40, &mut |_| {}).unwrap(), "Done");
        let err_stream = "data: {\"error\":{\"message\":\"OOM\"}}\n\ndata: [DONE]\n\n";
        assert!(consume_chat(err_stream.as_bytes(), false, 40, &mut |_| {}).is_err());
        let huge = format!(
            "data: {{\"choices\":[{{\"delta\":{{\"content\":\"{}\"}}}}]}}\n\ndata: [DONE]\n\n",
            "x".repeat(400)
        );
        assert!(consume_chat(huge.as_bytes(), false, 10, &mut |_| {}).is_err());
    }

    #[test]
    fn imperius_local_swarm_is_recognized_as_on_device() {
        assert!(on_device(&json!({"runtime": "Imperius", "name": "imperius-local-pisa"})));
        assert!(on_device(&json!({"runtime": "Imperius", "name": "imperius-local-apex"})));
        assert!(!on_device(&json!({"runtime": "Imperius", "name": "gpt-4:cloud"})));
    }

    #[test]
    #[ignore = "Requires live Imperius local proxy on 127.0.0.1:43111"]
    fn imperius_live_e2e_sse_streaming_from_beside() {
        let inv = inventory();
        assert!(
            inv.iter().any(|m| m["runtime"] == "Imperius" && m["name"] == "imperius-local-pisa"),
            "Imperius runtime not discovered in Beside inventory: {inv:?}"
        );
        let cfg = json!({"runtime": "Imperius", "name": "imperius-local-pisa"});
        let mut chunks = Vec::new();
        let prompt = concat!(
            "Beside Notebook Context (100% local on Mac):\n",
            "1. [Launch Checklist - Draft]: Customer invites scheduled for Friday Dec 11.\n",
            "2. [Lantern Meeting Note - Dec 4]: Team agreed to move customer invites from Friday Dec 11 to Monday Dec 14 at 10:00 AM PT after QA review.\n",
            "3. [Investor Email from Elena]: 'Hey, are customer invites still going out Friday? Need to align our tweet.'\n\n",
            "Task: Identify the date conflict with exact citations, and draft a concise 2-sentence reply to Elena."
        );
        let reply = infer_messages(
            &cfg,
            "You are Beside, an on-device personal assistant for Mac. Answer accurately using only the provided local notes.",
            &[],
            prompt,
            280,
            None,
            Some(&mut |delta: &str| chunks.push(delta.to_owned())),
        )
        .expect("Beside -> Imperius live SSE streaming failed");
        println!("=== BESIDE RUST -> IMPERIUS LIVE SSE REPLY ({} chunks) ===\n{}\n=== END ===", chunks.len(), reply);
        assert!(!chunks.is_empty(), "expected streaming SSE deltas from Imperius");
        assert!(reply.contains("Monday") || reply.contains("Dec 14"), "expected resolved Monday Dec 14 date in reply: {reply}");
    }
}

pub fn vision(model: &Value) -> bool {
    agent(3)
        .post(&format!("{OLLAMA}/api/show"))
        .send_json(json!({"model":model["name"]}))
        .ok()
        .and_then(|r| r.into_json::<Value>().ok())
        .is_some_and(|v| {
            v["capabilities"]
                .as_array()
                .is_some_and(|c| c.contains(&json!("vision")))
        })
}
pub fn photo_reply(
    model: &Value,
    system: &str,
    input: &Value,
    limit: u32,
    photos: &[Value],
    sink: Option<&mut dyn FnMut(&str)>,
) -> Res<String> {
    if matches!(model["runtime"].as_str(), Some("Imperius" | "MLX" | "LM Studio")) {
        let base = match model["runtime"].as_str() {
            Some("Imperius") => IMPERIUS,
            Some("MLX") => MLX,
            _ => STUDIO,
        };
        let mut content = vec![json!({"type":"text","text":input.to_string()})];
        for photo in photos.iter().filter_map(Value::as_str) {
            content.push(json!({"type":"image_url","image_url":{"url":format!("data:image/jpeg;base64,{photo}")}}));
        }
        let response = agent(120)
            .post(&format!("{base}/v1/chat/completions"))
            .send_json(json!({
                "model": model["name"],
                "stream": true,
                "temperature": 0,
                "max_tokens": limit,
                "messages": [
                    {"role": "system", "content": system},
                    {"role": "user", "content": content}
                ]
            }))
            .msg()?;
        return consume_chat(
            response.into_reader(),
            false,
            limit,
            sink.unwrap_or(&mut |_| {}),
        );
    }
    let response=agent(120).post(&format!("{OLLAMA}/api/chat")).send_json(json!({"model":model["name"],"stream":true,"think":false,"keep_alive":"15m","options":{"temperature":0,"num_predict":limit,"num_ctx":16384},"messages":[{"role":"system","content":system},{"role":"user","content":input.to_string(),"images":photos}]})).msg()?;
    consume_chat(
        response.into_reader(),
        true,
        limit,
        sink.unwrap_or(&mut |_| {}),
    )
}
