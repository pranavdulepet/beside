use crate::store::*;
use serde_json::{json, Value};
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};
struct Running {
    child: Child,
    projector: Option<PathBuf>,
    path: PathBuf,
    port: u16,
    token: String,
    last: Instant,
    ready: bool,
    prewarmed: bool,
}
// Serialize model switches and requests. Keep ownership of the child available
// to the quit handler while the model loads or an HTTP response is pending.
static REQUEST: Mutex<()> = Mutex::new(());
static RUNNING: Mutex<Option<Running>> = Mutex::new(None);
static EMBED_REQUEST: Mutex<()> = Mutex::new(());
static EMBED_RUNNING: Mutex<Option<Running>> = Mutex::new(None);
fn stop(r: &mut Option<Running>) {
    if let Some(mut r) = r.take() {
        let _ = r.child.kill();
        let _ = r.child.wait();
    }
}
pub fn reap(force: bool) {
    for (requests, state) in [(&REQUEST, &RUNNING), (&EMBED_REQUEST, &EMBED_RUNNING)] {
        if force {
            stop(&mut state.lock().unwrap());
        } else if let Ok(_request) = requests.try_lock() {
            let mut child = state.lock().unwrap();
            if child
                .as_ref()
                .is_some_and(|r| r.last.elapsed() > Duration::from_secs(900))
            {
                stop(&mut child);
            }
        }
    }
}
fn binary() -> Res<PathBuf> {
    let exe = std::env::current_exe().msg()?;
    let packaged = exe
        .parent()
        .unwrap()
        .join("../Resources/runtime/llama-server");
    if packaged.exists() {
        return Ok(packaged);
    }
    let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("runtime/llama-server");
    if cfg!(debug_assertions) && dev.exists() {
        Ok(dev)
    } else {
        Err("The bundled runtime is missing. Reinstall Beside.".into())
    }
}
pub(crate) fn is_inkling(config: &Value) -> bool {
    config["runtime"] == "Beside"
        && config["name"]
            .as_str()
            .is_some_and(|name| name.to_lowercase().contains("inkling"))
}
pub fn use_file(s: &Store, path: &Path) -> Res<Value> {
    let mut magic = [0; 4];
    std::fs::File::open(path)
        .msg()?
        .read_exact(&mut magic)
        .msg()?;
    if &magic != b"GGUF" {
        return Err("Choose a GGUF model file.".into());
    }
    let config = json!({"runtime":"Beside","name":path.file_stem().and_then(|n|n.to_str()).unwrap_or("Local model"),"path":path,"private":s.private()});
    if is_inkling(&config) {
        let ready = inkling_text(
            &config,
            "Reply OK.",
            &json!("Ready?"),
            4,
            true,
            Some(r#"root ::= "OK""#),
            &mut |_| {},
        )?;
        if ready.trim() != "OK" {
            return Err("The local model did not finish its readiness check.".into());
        }
    } else {
        crate::models::infer(&config, "Reply with one word.", "Ready?", 32)?;
    }
    if crate::plan::selected(&s.get("model")?) && crate::brain::status(s)?["mode"]=="cloud" {
        s.set("previousLocalModel",&config)?;
    } else { s.set("model", &config)?; }
    Ok(config)
}
pub fn infer(
    cfg: &Value,
    messages: Value,
    limit: u32,
    schema: Option<&Value>,
    sink: Option<&mut dyn FnMut(&str)>,
) -> Res<String> {
    let path = Path::new(cfg["path"].as_str().ok_or("Missing model file.")?);
    with_server(cfg, |h, port, token| {
        let mut body =
            json!({"model":cfg["name"],"messages":messages,"temperature":0,"max_tokens":limit,"cache_prompt":true});
        // Inkling counts internal reasoning against max_tokens even at minimum effort.
        // Reserve enough room for a visible answer, including small readiness checks.
        if path
            .file_name()
            .is_some_and(|v| v.to_string_lossy().to_lowercase().contains("inkling"))
        {
            body["reasoning_effort"] = json!("none");
            body["max_tokens"] = json!(limit.saturating_add(if limit <= 32 {
                128
            } else if limit >= 320 {
                1024
            } else {
                512
            }));
        }
        if cfg["directReply"] == true && body["reasoning_effort"] == "none" {
            body["reasoning_budget_tokens"] = json!(0);
            body["max_tokens"] = json!(limit);
        }
        if let Some(schema) = schema {
            body["response_format"] = json!({"type":"json_schema","json_schema":{"name":"result","strict":true,"schema":schema}});
        }
        body["stream"] = json!(sink.is_some());
        let response = h
            .post(&format!("http://127.0.0.1:{port}/v1/chat/completions"))
            .set("Authorization", &format!("Bearer {token}"))
            .send_json(body)
            .msg()?;
        if let Some(sink) = sink {
            return crate::models::consume_chat(response.into_reader(), false, limit, sink);
        }
        let v: Value = response.into_json().msg()?;
        v.pointer("/choices/0/message/content")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .ok_or("No completion from the bundled runtime.".into())
    })
}

/// Inkling's GGUF template distinguishes its text and thinking channels. Seed the
/// text channel for a short draft so the first sampled word belongs to the reply.
pub fn inkling_text_draft(
    cfg: &Value,
    instruction: &str,
    input: &Value,
    meal_blank: bool,
    sink: &mut dyn FnMut(&str),
) -> Res<String> {
    const MEAL: &str = r#"root ::= intro? "[what I ate]" ending?
intro ::= ("I had" | "i had" | "had" | "Had" | "I ate" | "i ate" | "just" | "Just") " "
ending ::= "." | ((" " | ", " | ". ") ("u?" | "you?" | "hbu?" | "wbu?" | "what about you?" | "what about u?" | "how about you?"))"#;
    inkling_text(
        cfg,
        instruction,
        input,
        72,
        true,
        meal_blank.then_some(MEAL),
        sink,
    )
}
pub fn inkling_text(
    cfg: &Value,
    instruction: &str,
    input: &Value,
    limit: u32,
    single_line: bool,
    grammar: Option<&str>,
    sink: &mut dyn FnMut(&str),
) -> Res<String> {
    let constraint = grammar.map(|rule| ("grammar", json!(rule)));
    inkling_completion(
        cfg,
        instruction,
        &[],
        input,
        limit,
        crate::brain::ThinkingEffort::Fast,
        single_line,
        constraint,
        sink,
    )
}

pub(crate) fn inkling_chat(
    cfg: &Value,
    instruction: &str,
    turns: &[crate::brain::ChatTurn],
    input: &Value,
    limit: u32,
    effort: crate::brain::ThinkingEffort,
    sink: &mut dyn FnMut(&str),
) -> Res<String> {
    inkling_completion(cfg, instruction, turns, input, limit, effort, false, None, sink)
}

pub(crate) fn inkling_reply(
    cfg: &Value,
    instruction: &str,
    input: &str,
    limit: u32,
    schema: Option<&Value>,
    sink: Option<&mut dyn FnMut(&str)>,
) -> Res<String> {
    let fields = serde_json::from_str(input).unwrap_or_else(|_| json!(input));
    let constraint = schema.map(|schema| ("json_schema", schema.clone()));
    let mut discard = |_: &str| {};
    inkling_completion(
        cfg,
        instruction,
        &[],
        &fields,
        limit,
        crate::brain::ThinkingEffort::Fast,
        false,
        constraint,
        sink.unwrap_or(&mut discard),
    )
}

pub(crate) fn format_inkling_prompt(
    instruction: &str,
    turns: &[crate::brain::ChatTurn],
    input: &Value,
    _effort: crate::brain::ThinkingEffort,
) -> String {
    let escape = |s: &str| s.replace('<', "\\u003c");
    // Inkling's 3x loop count is fixed (48 effective layers) and llama-server runs with
    // --reasoning off on /completion; keeping effort at 0 with the text channel seeded
    // prevents raw thought leakage into visible replies and keeps the KV prefix hot across turns.
    let mut prompt = format!(
        "<|message_system|><|content_text|>{instruction}<|end_message|><|message_system|><|content_text|>Thinking effort level: 0<|end_message|>"
    );
    for turn in turns {
        let u = escape(&turn.user);
        let a = escape(&turn.assistant);
        prompt.push_str(&format!(
            "<|message_user|><|content_text|>{u}<|end_message|><|message_model|><|content_text|>{a}<|end_message|><|content_model_end_sampling|>"
        ));
    }
    let quoted = escape(&input.to_string());
    prompt.push_str(&format!(
        "<|message_user|><|content_text|>{quoted}<|end_message|><|message_model|><|content_text|>"
    ));
    prompt
}

fn inkling_completion(
    cfg: &Value,
    instruction: &str,
    turns: &[crate::brain::ChatTurn],
    input: &Value,
    limit: u32,
    effort: crate::brain::ThinkingEffort,
    single_line: bool,
    constraint: Option<(&str, Value)>,
    sink: &mut dyn FnMut(&str),
) -> Res<String> {
    use std::io::{BufRead, BufReader};
    let prompt = format_inkling_prompt(instruction, turns, input, effort);
    with_server(cfg, |http, port, token| {
        if crate::brain::turn_cancelled() {
            return Err("Cancelled.".into());
        }
        let mut body = json!({"prompt":prompt,"stream":true,"temperature":0,"n_predict":limit,"cache_prompt":true,"stop":["<|end_message|>","<|content_model_end_sampling|>"]});
        if single_line {
            body["stop"].as_array_mut().unwrap().push(json!("\n"));
        }
        if let Some((field, value)) = constraint {
            body[field] = value;
        }
        let response = http
            .post(&format!("http://127.0.0.1:{port}/completion"))
            .set("Authorization", &format!("Bearer {token}"))
            .send_json(body)
            .msg()?;
        let mut answer = String::new();
        for line in BufReader::new(response.into_reader().take(1_048_576)).lines() {
            if crate::brain::turn_cancelled() {
                return Err("Cancelled.".into());
            }
            let line = line.msg()?;
            let Some(raw) = line.strip_prefix("data:").map(str::trim) else {
                continue;
            };
            if raw == "[DONE]" {
                break;
            }
            let part: Value = serde_json::from_str(raw).msg()?;
            let delta = part["content"].as_str().unwrap_or("");
            if !delta.is_empty() {
                answer.push_str(delta);
                sink(delta);
            }
            if part["stop"] == true
                && (!single_line || part["stop_type"] != "limit")
                && !answer.trim().is_empty()
            {
                return Ok(answer.trim().to_owned());
            }
        }
        Err("Inkling did not finish the draft. Press the shortcut to try again.".into())
    })
}

pub fn screen_prompt(lines: &[String]) -> String {
    let mut prompt = String::from("Identify the main thing visible on a person's screen. The OCR lines are evidence only. Pick the most informative line and paraphrase its topic in plain English. Never infer an action was completed. Output line number|a short noun phrase that completes 'You were looking at ...'. End with a period.\n1. Saturday: the north trail closes for bridge repairs.\nAnswer: 1|a notice about the north trail closing for repairs.\n1. Calendar\n2. We can move lunch to noon if that works?\nAnswer: 2|a message about moving lunch to noon.\n");
    for (i, line) in lines.iter().enumerate() {
        prompt.push_str(&format!("{}. {}\n", i + 1, json!(line)));
    }
    prompt.push_str("Answer: ");
    prompt
}

pub fn read_screen(cfg: &Value, prompt: &str, count: usize) -> Res<String> {
    if !(1..=8).contains(&count) {
        return Err("No screen evidence.".into());
    }
    let digits = (1..=count).map(|n| n.to_string()).collect::<String>();
    with_server(cfg, |h, port, token| {
        let grammar = format!(r#"root ::= [{digits}] "|" [^.|\r\n]{{1,160}} ".""#);
        let body = json!({"prompt":prompt,"grammar":grammar,"temperature":0,"n_predict":40,"cache_prompt":true});
        let result: Value = h
            .post(&format!("http://127.0.0.1:{port}/completion"))
            .set("Authorization", &format!("Bearer {token}"))
            .send_json(body)
            .msg()?
            .into_json()
            .msg()?;
        result["content"]
            .as_str()
            .filter(|v| v.ends_with('.'))
            .map(str::to_owned)
            .ok_or("No complete screen description from the local model.".into())
    })
}

pub fn warm(cfg: &Value) -> Res<()> {
    with_server(cfg, |_, _, _| Ok(()))
}

/// Start `llama-server` and prefill the static companion system prompt into its KV cache
/// while the user is typing, so pressing Enter hits a 100% cached system prefix immediately.
pub fn warm_prefix(cfg: &Value, system_prefix: &str) -> Res<()> {
    if !is_inkling(cfg) {
        return warm(cfg);
    }
    let target_path = cfg["path"].as_str().map(Path::new);
    let already_warm = RUNNING.lock().unwrap().as_ref().is_some_and(|r| {
        r.ready && r.prewarmed && target_path.is_some_and(|p| r.path == p)
    });
    if already_warm {
        return warm(cfg);
    }
    let prompt = format!(
        "<|message_system|><|content_text|>{system_prefix}<|end_message|><|message_system|><|content_text|>Thinking effort level: 0<|end_message|>"
    );
    with_server(cfg, |http, port, token| {
        let body = json!({
            "prompt": prompt,
            "stream": false,
            "n_predict": 1,
            "temperature": 0,
            "cache_prompt": true
        });
        if http
            .post(&format!("http://127.0.0.1:{port}/completion"))
            .set("Authorization", &format!("Bearer {token}"))
            .send_json(body)
            .is_ok()
        {
            if let Some(r) = RUNNING.lock().unwrap().as_mut() {
                r.prewarmed = true;
            }
        }
        Ok(())
    })
}

pub(crate) fn embedding_ready(path: &Path) -> bool {
    EMBED_RUNNING.try_lock().ok().is_some_and(|mut state| {
        state
            .as_mut()
            .is_some_and(|r| r.ready && r.path == path && r.child.try_wait().ok() == Some(None))
    })
}

pub(crate) fn passage_embedding(
    s: &Store,
    path: &Path,
    text: &str,
    warm_only: bool,
) -> Res<Vec<f32>> {
    let cfg =
        json!({"path":path,"private":s.private(),"embedding":true,"warmOnly":warm_only});
    with_server(&cfg, |http, port, token| {
        let response: Value = http
            .post(&format!("http://127.0.0.1:{port}/v1/embeddings"))
            .set("Authorization", &format!("Bearer {token}"))
            .send_json(json!({"input":text}))
            .msg()?
            .into_json()
            .msg()?;
        serde_json::from_value(response["data"][0]["embedding"].clone()).msg()
    })
}

fn with_server<T>(cfg: &Value, request: impl FnOnce(&ureq::Agent, u16, &str) -> Res<T>) -> Res<T> {
    let path = PathBuf::from(cfg["path"].as_str().ok_or("Missing model file.")?);
    let projector = cfg["projector"].as_str().map(PathBuf::from);
    let base = Path::new(
        cfg["private"]
            .as_str()
            .ok_or("Missing notebook directory.")?,
    );
    let embedding = cfg["embedding"] == true;
    let (requests, running) = if embedding {
        (&EMBED_REQUEST, &EMBED_RUNNING)
    } else {
        (&REQUEST, &RUNNING)
    };
    let warm_only = cfg["warmOnly"] == true;
    let _request = if warm_only {
        requests
            .try_lock()
            .map_err(|_| "The embedding model is busy.")?
    } else {
        requests.lock().unwrap()
    };
    let mut state = running.lock().unwrap();
    if crate::quitting() {
        return Err("Beside is quitting.".into());
    }
    let live_same = state.as_mut().is_some_and(|r| {
        r.path == path
            && (r.projector == projector || (projector.is_none() && r.projector.is_some()))
            && r.child.try_wait().ok() == Some(None)
    });
    let live_ready = live_same && state.as_ref().is_some_and(|r| r.ready);
    static LOCAL_POOL: std::sync::LazyLock<ureq::Agent> = std::sync::LazyLock::new(|| {
        ureq::AgentBuilder::new()
            .redirects(0)
            .try_proxy_from_env(false)
            .timeout_read(Duration::from_secs(120))
            .build()
    });
    let h = &*LOCAL_POOL;
    if !live_ready && warm_only {
        return Err("The embedding model is cold.".into());
    }
    if !live_ready {
        let (port, token, pidfile, keyfile, server, mut retried_baseline) = if live_same {
            // A previous turn cancelled while the server was still loading weights.
            // Reuse the loading child and wait for /health instead of spawning a duplicate.
            let r = state.as_ref().unwrap();
            let port = r.port;
            let token = r.token.clone();
            drop(state);
            let pidfile = base.join(if embedding { "embedding.pid" } else { "runtime.pid" });
            let keyfile = base.join(if embedding { "embedding.key" } else { "runtime.key" });
            let server = binary()?;
            (port, token, pidfile, keyfile, server, true)
        } else {
            stop(&mut state);
            let pidfile = base.join(if embedding {
                "embedding.pid"
            } else {
                "runtime.pid"
            });
            let server = binary()?;
            let keyfile = base.join(if embedding {
                "embedding.key"
            } else {
                "runtime.key"
            });
            if let Ok(old) = std::fs::read_to_string(&pidfile) {
                if let Ok(pid) = old.trim().parse::<u32>() {
                    // A PID can be reused after a crash. Only clean up the helper launched
                    // with this notebook's private keyfile and the packaged executable.
                    if let Ok(out) = Command::new("/bin/ps")
                        .args(["-ww", "-p", &pid.to_string(), "-o", "command="])
                        .output()
                    {
                        let command = String::from_utf8_lossy(&out.stdout);
                        let owns = command
                            .trim_start()
                            .starts_with(&format!("{} ", server.display()))
                            && command.contains(&format!(" --api-key-file {} -m ", keyfile.display()));
                        if owns {
                            let _ = Command::new("/bin/kill")
                                .args(["-TERM", &pid.to_string()])
                                .status();
                        }
                    }
                }
            }
            let port = std::net::TcpListener::bind("127.0.0.1:0")
                .msg()?
                .local_addr()
                .msg()?
                .port();
            let token = id() + &id();
            atomic(&keyfile, token.as_bytes())?;
            let child = spawn_llama(&server, port, &keyfile, &path, projector.as_deref(), embedding, !embedding)?;
            let _ = atomic(&pidfile, child.id().to_string().as_bytes());
            *state = Some(Running {
                child,
                projector: projector.clone(),
                path: path.clone(),
                port,
                token: token.clone(),
                last: Instant::now(),
                ready: false,
                prewarmed: false,
            });
            drop(state);
            (port, token, pidfile, keyfile, server, embedding)
        };
        // Wait for readiness; if optimized KV flags are unsupported by a custom runtime
        // binary and the server exits immediately, transparently fall back to baseline flags.
        let start = Instant::now();
        loop {
            if crate::brain::turn_cancelled() {
                return Err("Cancelled.".into());
            }
            let exited = {
                let mut state = running.lock().unwrap();
                let r = state.as_mut().ok_or("The local runtime stopped.")?;
                if start.elapsed() > Duration::from_secs(80) {
                    stop(&mut state);
                    return Err("Model loading timed out.".into());
                }
                r.child.try_wait().msg()?.is_some()
            };
            if exited {
                if !retried_baseline {
                    retried_baseline = true;
                    let child = spawn_llama(&server, port, &keyfile, &path, projector.as_deref(), embedding, false)?;
                    let _ = atomic(&pidfile, child.id().to_string().as_bytes());
                    let mut state = running.lock().unwrap();
                    *state = Some(Running {
                        child,
                        projector: projector.clone(),
                        path: path.clone(),
                        port,
                        token: token.clone(),
                        last: Instant::now(),
                        ready: false,
                        prewarmed: false,
                    });
                    continue;
                }
                let mut state = running.lock().unwrap();
                *state = None;
                return Err("The local runtime could not load this model.".into());
            }
            if h.get(&format!("http://127.0.0.1:{port}/health"))
                .call()
                .is_ok()
            {
                let mut state = running.lock().unwrap();
                if let Some(r) = state.as_mut() {
                    r.ready = true;
                    r.last = Instant::now();
                }
                break;
            }
            std::thread::sleep(Duration::from_millis(120));
        }
        return request(&h, port, &token);
    }
    let r = state.as_mut().unwrap();
    r.last = Instant::now();
    let port = r.port;
    let token = r.token.clone();
    drop(state);
    request(&h, port, &token)
}

fn spawn_llama(
    server: &Path,
    port: u16,
    keyfile: &Path,
    path: &Path,
    projector: Option<&Path>,
    embedding: bool,
    optimized: bool,
) -> Res<Child> {
    let ctx = if embedding {
        "4096"
    } else if optimized {
        "16384"
    } else {
        "8192"
    };
    let mut cmd = Command::new(server);
    cmd.args([
        "--host",
        "127.0.0.1",
        "--port",
        &port.to_string(),
        "-c",
        ctx,
        "--parallel",
        "1",
        // Short classification and readiness requests need their budget for visible output.
        "--reasoning",
        "off",
        "--no-webui",
        "--offline",
        "--api-key-file",
    ])
    .arg(keyfile)
    .arg("-m")
    .arg(path);
    if embedding {
        cmd.args(["--embedding", "--pooling", "mean"]);
    } else if optimized {
        // Keep native f16 KV cache (faster on Apple Silicon Metal and required for
        // Inkling's hybrid SSM/gated-delta-net checkpoint caching) with 16K context.
        cmd.args(["-fa", "auto"]);
    }
    cmd.args(
        projector
            .iter()
            .flat_map(|p| [std::ffi::OsStr::new("--mmproj"), p.as_os_str()]),
    )
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .spawn()
    .msg()
}
