# How Beside works

Beside has two entry points: a **floating sheet** (**⌥⇧Space**) beside whatever app you are using, and a **notebook** for longer conversations, preferences, sources, and connections. Both share one Rust core on the Mac. The React interface talks to Tauri commands with streaming updates, while Objective-C bridges handle macOS screen capture, Vision OCR, Accessibility trees, speech, and Calendar. [Desktop entry point](../src-tauri/src/main.rs) · [Command dispatch](../src-tauri/src/app.rs)

## From a shortcut to a reply

```mermaid
flowchart LR
    A["`⌥⇧Space or
    Voice Hold`"] --> B["`Window + OCR
    & Selection`"]
    B --> C["`Hybrid Retrieval
    FTS5 BM25 + 192d JL Vectors → RRF`"]
    C --> D{"Route"}
    D -->|Exact quote / Baggage / Pointer| E["`Fast / Dedicated Path
    ~50 ms quotes, live overlay`"]
    D -->|Local default| F["`Bundled llama-server
    Metal, KV Prefix Cache`"]
    D -->|Optional cloud| G["`Privacy Bridge
    Redact / Mask / Tinfoil TEE`"]
    F --> H["`ToolStreamGate &
    CountStream Guard`"]
    G --> H
    H --> I["`Streamed Reply +
    Verifiable Receipts`"]
```

1. **Identify the window.** On **⌥⇧Space**, Beside records the active window or selection under your screen settings. With screen memory on, the observer checks foreground identity every ~250 ms, schedules a capture plus a follow-up check ~550 ms after a window switch, and samples unchanged windows every ~5 seconds. OCR, macOS permissions, and app rendering affect when readable text lands. [Observer](../src-tauri/src/activity.rs) · [macOS capture](../src-tauri/activity.m)
2. **Gather evidence.** Beside searches eligible sources and selects excerpts that fit the model’s prompt budget. For a lookup with a concrete amount or name, Beside can check beyond the first six matches and show the original line. Questions about saved Notes or Mail work with those apps closed. Folder documents, the active screen, and linked prior replies each pass their own permission checks. [Passage search](../src-tauri/src/activity.rs) · [Excerpt selection](../src-tauri/src/activity/excerpts.rs) · [Folder documents](../src-tauri/src/activity_documents.rs)
3. **Choose how to answer.** Dedicated fast paths handle exact screen quotations, baggage estimates, and on-screen control pointers. Public fact and citation lookups search from the words in the question and show the supporting passage. Other general questions go through the selected model with up to two rounds of tools (`search_memory`, `read_file`, `search_web`, `fetch_webpage`). Unmasked cloud providers use native structured function calls. Local models use short text directives. [Assistant tools](../src-tauri/src/agent_loop.rs) · [Baggage decisions](../src-tauri/src/activity/baggage.rs)
4. **Return the answer and its sources.** Replies stream live with clickable source receipts. For UI guidance, the overlay verifies app, window, and bounds before drawing a pointer. Beside never clicks or sends on your behalf. [Floating sheet](../src/Activity.tsx) · [Overlay](../src-tauri/src/overlay.rs)

**Only when I ask** skips background capture entirely: the shortcut holds one window in memory for up to ten minutes to answer locally without writing a screen-history entry (the chat turn itself can still save your question, reply, and quoted line). [On-demand window](../src-tauri/src/point.rs)

## Inference & retrieval engineering

### Looped-transformer inference (Inkling 2 Mini)

On 32 GB+ Macs, Beside’s default local model is **Inkling 2 Mini** (11.7 GB `IQ3_XXS` GGUF) — a **24-physical-layer sparse MoE looped transformer** (26.4B total parameters, 8 of 128 SwiGLU experts active per pass) whose **middle 12 layers loop 3× per token**, yielding **48 logical layers of depth** without the memory footprint of 48 distinct weight layers.

```mermaid
flowchart LR
    P["`System Prefix
    Warmed on sheet open`"] --> E["`6 Entry Layers
    1× pass`"]
    E --> M["`12 Middle MoE Layers
    Loops 3× per token = 36 passes`"]
    M --> X["`6 Exit Layers
    1× pass → 48 effective layers`"]
    X --> G["`Channel-Seeded /completion
    Text channel directly, effort=0`"]
    G --> S["`ToolStreamGate
    Token-1 streaming`"]
```

Running a looped transformer interactively on a laptop requires four specific optimizations in [bundled.rs](../src-tauri/src/bundled.rs):

- **Speculative KV-prefix prefill (`warm_prefix`):** Because every prompt token passes through 48 effective layers, uncached prefill dominates time-to-first-token. Opening the floating sheet triggers `warm_prefix` in the background, prefilling the static system prompt into Metal’s KV cache (`cache_prompt: true`, native `f16` KV cache, `-fa auto`, 16K context) while you type. Follow-up turns preserve a byte-identical prefix so the KV cache stays hot across turns instead of re-running 48 layers over the system instructions.
- **Channel-seeded direct `/completion`:** On standard chat endpoints, Inkling spends tokens in its hidden thinking channel (eating into `max_tokens` or leaking raw chain-of-thought into short replies). Beside formats Inkling’s native delimiters (`<|message_system|>`, `<|message_model|><|content_text|>`), pins `Thinking effort level: 0`, and seeds the text channel directly — keeping its fixed 3× recurrent depth (48 logical layers) while ensuring token 1 is visible answer text.
- **GBNF grammar-constrained decoding:** Structured local tasks — screen topic extraction (`line_index|short phrase.`), shopping-list quantities, readiness probes, and blank-preserving reply drafts — pass exact GBNF grammars to `llama-server` so quantized local models cannot drift out of schema.
- **Zero-TTFT `ToolStreamGate` + parallel tool execution:** Rather than buffering an entire local reply to detect tool calls, `ToolStreamGate` inspects only the leading characters. Normal replies stream on character 1 with zero buffering delay; replies starting with `[[tool:` are suppressed cleanly and up to three tool calls execute in parallel via `std::thread::scope`. [Tool loop](../src-tauri/src/agent_loop.rs)

### Stream-buffered hallucination guard (`CountStream`)

Small local models frequently turn “not mentioned in your notes” into “you own zero.” On personal ownership questions (*“How many X do I own?”*), `CountStream` streams normal sentences immediately as tokens arrive, but holds any sentence asserting zero ownership (`none`, `0`, `don’t own any`) until the backend verifies whether the admitted personal records actually establish a dated zero or disposal (e.g., *“sold them all”*) — replacing unsupported zeros with an explicit abstention. [Inventory grounding](../src-tauri/src/activity/excerpts/inventory.rs)

### Hybrid retrieval & 192-dim Johnson-Lindenstrauss vectors

Saved screens, Apple Notes, and Mail share an FTS5 text index and a versioned **192-dimensional** `sqlite-vec` index inside SQLCipher:

- **Deterministic sparse JL projection:** Both Apple’s zero-download on-device sentence encoder and optional 768-dim **EmbeddingGemma 300M** vectors are projected into a compact L2-normalized 192-dim space using deterministic sparse random hashing (3 signed projections per input dimension). This keeps the encrypted vector store compact and fast while partitioning spaces (`apple-jl1-*`, `beside-jl1-*`) so incompatible encoders never mix in cosine search.
- **Non-blocking warm-up:** If EmbeddingGemma is installed but its separate loopback `llama-server --embedding --pooling mean` process is cold, foreground queries immediately use Apple’s native encoder while warming EmbeddingGemma in a background thread.
- **Reciprocal Rank Fusion (RRF):** General search retrieves up to 24 FTS5 BM25 matches and up to 16 vector neighbors, fusing ranks with `1 / (61 + r)` before returning up to six passages (alongside source reuse and adjacent screen events when relevant). [Index schema](../src-tauri/src/activity.sql) · [Encoders and indexing](../src-tauri/src/activity/vectors.rs) · [Measured benchmarks](performance.md)

## How memory changes

- **Content-addressed working context (within a chat):** Beside keeps the eight most recent turns live and propagates source IDs across source-backed follow-ups. During idle time, the local model selects up to 16 key line references from older turns, each pinned by `(turn_id, line_index, sha256)`. Recalled lines are verified against their SHA-256 hash instead of relying on lossy re-summarization, recognizing explicit updates like *“the deadline is now Friday.”* [Working context](../src-tauri/src/floating_chats/task_context.rs) · [Follow-up history](../src-tauri/src/floating_chats/history.rs)
- **Temporal memory & skills (across chats):** Dated memories track both when a fact applied and when Beside learned it; a newer fact on the same topic closes the earlier validity window. Corrections, memories, and learned skills live as readable Markdown files — model weights stay untouched. [Temporal memory](../src-tauri/src/memory.rs) · [Skills](../src-tauri/src/conversation.rs)
- **No-regression replay gate (during idle time):** Automatic promotion of a candidate writing rule runs offline replay against later real examples and only promotes if it improves at least one graded case with **zero regressions** on any tested case. [Scheduler](../src-tauri/src/jobs.rs) · [Replay and promotion](../src-tauri/src/memory.rs) · [Corrections](../src-tauri/src/correction.rs)

## When the menu bar dot appears

With screen memory and suggestions on, Beside evaluates permitted foreground text locally for a matching saved note, visible error, reply context, or upcoming Calendar brief. It waits for a ~1.5-second typing pause, enforces a 90-second default cooldown, expires offers after four minutes, and suppresses dismissed suggestions for seven days. [Suggestion logic](../src-tauri/src/proactive.rs) · [Calendar access](../src-tauri/src/proactive/calendar.rs) · [Suggestion evaluation](performance.md#how-often-did-it-get-the-answer-right)

## Model routing & execution

The packaged app bundles a pinned arm64 Metal `llama.cpp` server bound to loopback with a per-launch random API key. Built-in downloads match Mac RAM — **Gemma 4 E2B** (8 GB), **Gemma 4 12B** (16 GB), and **Inkling 2 Mini** (32 GB+) — alongside custom GGUF files and local Ollama, LM Studio, or MLX servers. [Runtime](../src-tauri/src/bundled.rs) · [Model sizes and hashes](../src-tauri/src/weights.rs)

In optional cloud mode, requests that require local-only evidence can stay on the local model, and direct lookups skip extra search only when the selected model holds an intact answering passage (filtered or masked passages keep search available). Automatic background learning — reflection, prediction scoring, skill writing, and replay — always uses an on-device model and waits if none is ready; the background scheduler has no access to cloud provider transports. [Model routing](../src-tauri/src/brain.rs) · [Notebook reading](../src-tauri/src/engine.rs) · [Provider boundary](../src-tauri/src/providers.rs)

## Storage, forgetting and sharing

| Location | Contents and access |
| --- | --- |
| `~/Beside/.beside/moments.db` | SQLCipher database for screen text and previews, imports, FTS5/vector indexes, floating chats, working context, settings, and access logs. Protected by a notebook-specific 32-byte key in macOS Keychain. |
| `~/Beside/scroll/` and `~/Beside/desk/` | Plain Markdown files for approved profile sections, skills, dated memories, and notebook chats, versioned in a local Git repo. |
| `.beside/activity-journal/` and `.beside/meetings/` | Optional readable daily screen journals and user-started meeting recordings. |
| Export destination | Plain ZIP archive of readable notebook files and saved chats at the path you pick. |

Screen text expires after 30 days and previews after 24 hours. Removing an import or forgetting a screen transactionally reconciles referenced passages, affected replies (including uncited passages that reached the model), and dependent follow-ups, while keeping your own questions, unrelated turns, and quotations backed by a surviving source. A notebook revision counter prevents a stale open sheet from writing forgotten material back. [Storage](../src-tauri/src/store.rs) · [Import reconciliation](../src-tauri/src/floating_chats/import_quotes.rs) · [Exports](../src-tauri/src/notebook_data.rs)

Before any optional cloud request, Rust rechecks provider consent, screen settings, and source revisions. Imported Notes, Mail, Messages drafts, local folders, and the open-window inventory stay local. Mandatory redaction strips recognized API/private keys and Luhn-validates credit card numbers (including Unicode digits); optional masking replaces recognized names, emails, phone numbers, and home paths with per-request aliases and keeps screen images local. The optional **Tinfoil** confidential helper runs in an isolated Go child process with a cleared environment (`env_clear()`), verifying remote enclave attestation before Rust sends the prompt. [Cloud boundary](../src-tauri/src/brain.rs) · [Masking & redaction](../src-tauri/src/privacy_bridge.rs) · [Confidential transport](../src-tauri/src/brain/confidential.rs) · [What leaves the Mac](guide.md#models-web-search-and-cloud-sharing)

Connected agents use MCP over a local stdio-to-Unix-socket relay or authenticated loopback HTTP with per-agent revocable tokens, section checkboxes, and read logging. **Answer for me** only replies automatically on low-stakes fixed-choice preference questions after at least **20 reviewed practice predictions** on that exact agent, scope, question, and choices clear your confidence threshold; everything else queues for you. [Agent policy](../src-tauri/src/seal.rs) · [Transport](../src-tauri/src/transport.rs) · [Security](../SECURITY.md)
