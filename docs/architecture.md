# How Beside Works

Most desktop AI tools live in a browser tab or an isolated chat window. They forget what you were looking at five minutes ago, ask for the same preferences every session, and force an awkward tradeoff: either ship your screen and notes to a cloud API, or run a local model that feels slow and loses track of context.

Beside is an attempt to solve that tradeoff directly on an Apple silicon Mac. You press **⌥⇧Space** in any app to ask about what is on your screen or what you read earlier, get quiet suggestions during pauses in typing when something matches your notes, and build a personal memory over time in plain files you own. Other tools like Claude Code, Codex, and Cursor can read selected slices of that memory locally over MCP.

This post walks through the main engineering and applied-AI decisions behind Beside, what actually moved the needle in practice, and where the current design still has real limitations.

---

## 1. The System at a Glance

Beside is a Tauri v2 desktop app split into three layers:

```text
React + Vite UI (src/)
  ├── Floating sheet (⌥⇧Space)     — quick asks, pointers, voice, suggestions
  └── Notebook window              — Memory, Connections, Chat, Settings
            │  single Tauri command + streaming events
            ▼
Rust Core (src-tauri/src/)
  ├── Storage & encryption         — SQLCipher moments.db + macOS Keychain + Git-backed Markdown
  ├── Memory & retrieval           — 5-layer context, FTS5 + sqlite-vec hybrid search, idle compaction
  ├── Inference & tool loop        — bundled llama-server, Ollama/LM Studio/MLX, optional cloud + privacy bridge
  └── Local MCP server             — Unix socket stdio relay + scoped agent auth
            │  C FFI (static lib)
            ▼
Objective-C macOS Bridges (src-tauri/*.m)
  └── ScreenCaptureKit, Vision OCR, Accessibility tree + overlay, SFSpeechRecognizer, EventKit, NaturalLanguage
```

The split is deliberate. React handles presentation and nothing else. Rust owns database locking, key management, retrieval, prompt construction, sidecar lifecycles, and privacy checks. Seven small Objective-C modules call Apple's native frameworks directly instead of shelling out to scripts or polling fragile AppleScript wrappers.

Everything lives inside `~/Beside`. Operational state (screen history, search indexes, floating chats, audit logs) sits in a SQLCipher-encrypted SQLite database (`.beside/moments.db`) whose 32-byte key lives in macOS Keychain. The durable preferences and memories you approve are mirrored to plain Markdown under `scroll/` (versioned with local Git) and `desk/`, so you can inspect, edit, or delete them in any text editor.

---

## 2. Five Layers of Memory (and Why We Avoid LLM Summaries)

A common mistake in personal AI apps is stuffing everything into one vector store or summarizing old chat turns with an LLM. Vector-only search misses exact filenames, error codes, and proper nouns. Summary-based memory quietly drifts over time: once a model paraphrases a deadline, constraint, or preference slightly wrong, that hallucination gets treated as ground truth in every future turn.

To avoid both failure modes, Beside separates context into five layers based on how long it should live and how strictly it needs to be verified.

### Layer 1: Ephemeral screen and workspace context

When screen memory is on, a background thread ([activity.rs](../src-tauri/src/activity.rs)) checks the frontmost window every ~250 ms via `ScreenCaptureKit`, Apple Vision OCR, and the Accessibility tree. When you switch windows, it captures immediately and schedules one 550 ms follow-up sample so editors and browsers finish painting before text is read. While you stay in the same window, polling drops to every 5 seconds.

At ask time, Beside skips synchronous OCR unless the latest observation is at least 15 seconds stale. That keeps OCR off the critical path for time-to-first-token (TTFT). If you use **Only when I ask** mode, the snapshot captured on `⌥⇧Space` lives only in RAM with a 10-minute expiry and is never written to SQLite.

### Layer 2: Hybrid episodic retrieval (FTS5 + `sqlite-vec`)

Saved screen passages and imported Notes/Mail are indexed in two places at once: an SQLite FTS5 index (`porter unicode61`, weighting title 3x, source 2x, body 1x) and a `sqlite-vec` (`vec0`) table storing 192-dimensional `f32` vectors partitioned by embedding space.

At query time, Beside runs both lexical search (BM25) and nearest-neighbor vector search (`k = 64`, L2 distance `< 0.78`), then combines the top 16 from each using Reciprocal Rank Fusion ([activity/vectors.rs](../src-tauri/src/activity/vectors.rs)):

$$\text{score}(id) = \sum_{L \in \{\text{lexical},\,\text{semantic}\}} \frac{1}{61 + \text{rank}_L(id)}$$

Out of the box, Beside uses Apple's built-in `NaturalLanguage` sentence embeddings so search works immediately with zero extra download. Users can optionally install **EmbeddingGemma 300M** (`Q8_0`, 334 MB) in Settings, which runs offline through a dedicated loopback `llama-server --embedding --pooling mean` process (~0.6 s cold load, ~7 ms warm embedding on Apple silicon).

Because `vec0` stores fixed-width 192-dim vectors regardless of whether the encoder is Apple NL or 768-dim EmbeddingGemma, dense outputs pass through a deterministic sparse Johnson-Lindenstrauss projection (three signed SplitMix64 probes per input coordinate, then L2 normalization). To keep foreground queries from ever stalling on a cold embedding server, ask-time retrieval always calls the embedder with `warm_only = true`: if EmbeddingGemma is cold, Beside answers immediately using Apple's native vector partition and warms the dense embedder in the background. While the Mac is idle, a background worker backfills older rows into the dense space in 24-row batches.

### Layer 3: Pointer-based compaction for long chats

In floating conversations longer than 8 turns ([floating_chats/task_context.rs](../src-tauri/src/floating_chats/task_context.rs)), Beside keeps the 8 most recent turns verbatim and compacts older turns into at most 16 pointers. Each pointer is a `{turn, line, hash}` struct referencing a specific line in an earlier encrypted turn along with its SHA-256 digest.

During idle compaction, the model is constrained by JSON schema to return only integer line indices (`retain: integer[]`). It is never allowed to rewrite or summarize the text itself. When a later turn loads working context, Beside resolves each pointer against the stored turn and re-checks the SHA-256 digest. Explicit user updates ("actually, X is now Y") retire older pointers for that subject so stale instructions do not linger.

### Layer 4: Temporal personal memory

Personal facts decay at different speeds. Saying "I'm at the airport today" should expire quickly, a project preference might matter for a month, and a writing habit can stay relevant for a year. [memory.rs](../src-tauri/src/memory.rs) assigns extracted notes one of three temporal scales:

| Scale | Examples | Expiry | Decay half-life |
| --- | --- | --- | --- |
| `moment` | "today / tomorrow I am..." | 2 days | 2 days |
| `phase` | `project/*` | 35 days | 21 days |
| `trait` | `home`, `person/*`, `preference/*` | Until superseded or closed | 120 days |

One subtle bug we had to design around is **preference resurrection**. Suppose you once said "keep updates detailed", later changed it to "keep updates to three bullets", and later retired that rule because the project ended. If retiring the newer note simply deletes it, the older note becomes active again. To prevent that, `memory::timeline` groups notes by topic sorted by `(validFrom, learnedAt, id)` and caps every older note's `validUntil` at its immediate successor's `validFrom`, even if that successor is later closed.

At query time, active memories matching the prompt are ranked and capped at the top 8:

$$\text{score} = 4 \cdot \text{overlap} + \ln(1 + \min(\text{repeat\_days}, 6)) + 2 \cdot \text{importance} + 0.5^{\,\text{age\_days} / \text{half\_life}}$$

This balances lexical relevance, whether a habit showed up across multiple distinct days, explicit user importance, and time decay.

### Layer 5: Git-backed profile and holdout-evaluated learning

Approved preferences live in six plain Markdown files under `scroll/` (`deciding.md`, `writing.md`, `words.md`, `goals.md`, `facts.md`, `people/relationships.md`), committed to a local Git repo with hooks disabled (`core.hooksPath=/dev/null`).

When Beside extracts candidate preferences from past conversations in the background ([jobs.rs](../src-tauri/src/jobs.rs), [engine.rs](../src-tauri/src/engine.rs)), it splits behavioral examples into a `train` set and a held-out `test` set. Candidate rules are drafted from `train`, then evaluated via blind predictions on `test` graded `0..3` against what you actually wrote or chose (using a `root ::= [0-3]` GBNF grammar on local Inkling runs). A candidate update is only promoted when held-out accuracy improves without regressions.

---

## 3. Making Local Inference Feel Fast on Apple Silicon

Running a capable local model on a laptop is mostly a prefill problem. Decoding short companion replies at 30–60 tok/s feels snappy once the first token arrives; waiting 7 seconds before anything prints makes a floating shortcut unusable.

Beside bundles a pinned `llama.cpp` (`b12633`, arm64 Metal) server ([bundled.rs](../src-tauri/src/bundled.rs)) launched loopback-only on an ephemeral port with a per-launch `0600` API key file. On 32 GB+ Macs, the default local model is **Inkling 2 Mini** (`IQ3_XXS`, 11.66 GB, optional 639 MB vision projector); on 16 GB+ Macs it falls back to **Gemma 4 12B** (`Q4_0`, 6.98 GB). Beside also auto-discovers Ollama (`:11434`), LM Studio (`:1234`), and MLX (`:8080`).

Inkling 2 Mini is an interesting runtime target: it is a looped MoE model with 24 physical layers where layers 6–17 loop 3x (48 effective layers per token), mixed with hybrid state-space (`gated_delta_net`) layers. Because every uncached prompt token traverses 48 effective layers, getting KV cache reuse right mattered far more than almost any other optimization.

Four concrete things made the biggest difference in live M4 Pro benchmarks:

1. **Keep native `f16` KV cache (do not quantize KV on looped attention).** We tested `-ctk q8_0 -ctv q8_0` expecting lower memory bandwidth to help. Instead, Turn 1 TTFT regressed by **32–38%** because per-token KV dequantization overhead compounds across looped attention passes. Keeping native `f16` with `-fa auto` and `-c 16384` was consistently faster and preserves `llama.cpp`'s hybrid SSM/delta-net checkpoint caching.
2. **Pre-warm the system prefix the moment `⌥⇧Space` fires.** While the user is typing their question, Beside triggers a 1-token background prefill (`bundled::warm_prefix`) of the exact static companion system prompt (`COMPANION_SYSTEM + TOOL_INSTRUCTIONS`).
3. **Keep volatile values out of the system prompt.** Earlier builds put the current minute (`current_local_time`) in the system prompt, which silently busted the KV cache every 60 seconds and prevented `warm_prefix` from matching. Moving timestamps into the per-turn user JSON payload and sharing one byte-identical system prefix across both general and screen-memory paths brought Turn 1 KV cache hit from **0% to 88.7%**, cutting Turn 1 TTFT from **7.0 s down to 1.9 s**.
4. **Match Inkling's exact turn delimiters on `/completion`.** Serializing multi-turn Inkling prompts directly against `/completion` with the exact `<|end_message|><|content_model_end_sampling|>` sequence stored in `llama-server`'s slot cache raised Turn 2 KV cache hit to **91.7%** and avoided raw chain-of-thought leaking into visible replies (by holding `Thinking effort level: 0` with `<|content_text|>` seeded).

When a user opts into a cloud provider (ChatGPT OAuth, Claude, Gemini, OpenAI, OpenCode Zen, OpenRouter, Custom HTTPS, or Tinfoil), Beside keeps the same principle: persistent `ureq::Agent` pools to avoid repeated TLS handshakes, explicit Anthropic `cache_control: {"type": "ephemeral"}` breakpoints on the system prompt, tool definitions, and prior assistant boundary, and **cache-sticky auto tiering** ([brain.rs](../src-tauri/src/brain.rs)). Standalone quick asks route to a provider's fast tier (`claude-haiku-4-5`, `gpt-4.1-mini`, `gemini-2.5-flash`), while multi-turn threads stay pinned to one model so prefix caches are never split mid-conversation. If the network is offline and a local model is installed, cloud turns automatically fail over to the local runtime.

---

## 4. Tool Loop, On-Screen Grounding, and Quiet Proactivity

### Hybrid 2-hop parallel tool loop

Both local and cloud turns share a bounded 2-hop tool loop ([agent_loop.rs](../src-tauri/src/agent_loop.rs)) with four tools:

- `search_web`: Exa primary, Brave fallback (if configured), DuckDuckGo fallback. Before anything hits the network, `sanitize_web_query` strips emails, phone numbers, file paths, API keys, and private tokens.
- `fetch_webpage`: gated by `public_url`, which rejects loopback addresses, RFC 1918 private IPs, `file://`, and non-HTTPS schemes.
- `search_memory`: runs the hybrid FTS5 + `sqlite-vec` query respecting `activityEpoch` and active source permissions (and excluding private/sensitive sources on cloud turns).
- `read_file`: canonicalizes paths strictly inside explicitly permitted folders.

Cloud providers receive native structured tool declarations. Local OSS models emit line-oriented `[[tool:name|arg]]` directives parsed through `ToolStreamGate`. The gate buffers tokens only while the output prefix could still match `[[tool:`; normal direct answers stream on the very first non-matching token with zero latency penalty. If a model emits multiple tool calls in one hop, they run concurrently inside `std::thread::scope`.

### On-screen pointing without stale highlights

When you ask where to click in an app ([overlay.rs](../src-tauri/src/overlay.rs), [overlay.m](../src-tauri/overlay.m)), Beside captures the active window's Accessibility tree fused with Vision OCR bounding boxes, along with `(pid, wid, bundle, windowFrame)`. Before painting highlights or replaying a saved step, it checks that the window identity and frame still match. If you move, switch, or close the window, the overlay clears immediately rather than highlighting the wrong coordinates.

### Cancellation and smooth streaming

Every ask increments a global `AtomicU64` (`TURN_GEN`) and runs under a thread-local `TurnGuard`. Clicking Stop, pressing `Esc`, or starting a new ask bumps `TURN_GEN`, and every streaming loop checks `turn_cancelled()` per SSE chunk so sockets close immediately. On the frontend, incoming deltas batch into `requestAnimationFrame`, auto-scroll yields as soon as you scroll up, and live floating-sheet growth quantizes upward in 32 px non-animated steps while streaming so AppKit frame animations do not stutter.

### Quiet suggestions

When suggestions are enabled ([proactive.rs](../src-tauri/src/proactive.rs)), the watcher checks new screen captures against saved notes, preferences, visible error lines, reply contexts, and upcoming EventKit meetings. It holds candidate nudges until `keyboard_idle_seconds` shows a pause in typing, expires them after 4 minutes, and records dismissals for 7 days. Each accept (`+1`) or dismiss (`-1`) updates a per-`(SHA-256(app), kind)` feedback balance clamped to `[-8, 3]`, adjusting candidate scores by `balance * 9` and automatically suppressing any `(app, kind)` pair once `balance <= -4`.

---

## 5. Privacy Enforcement and External Agents (MCP)

Privacy boundaries are easiest to break through concurrency bugs: a user forgets a screen or revokes cloud access while a background request is already assembling context. Beside handles that in three places:

1. **Transactional forgetting and epoch fencing:** Deleting an `activity` row triggers SQLite cascades that remove its vector row, FTS entry, JPEG preview, dependent habits, and linked floating-chat turns in one transaction ([activity.sql](../src-tauri/src/activity.sql)). Any forget or scope change bumps `activityEpoch`; in-flight tasks verify their captured epoch before writing anything back.
2. **Pre-dispatch `CloudGrant` + reversible pseudonymization:** Before prompt assembly, Beside snapshots `brainSettings`, `activityEpoch`, `generation`, and `sourceRevision`, and re-verifies all four immediately before opening a cloud socket ([brain.rs](../src-tauri/src/brain.rs)). `cloud_input` strips open-window dumps, private/restricted notes, and turns previously sent to a different provider. When **Mask identifying text** is enabled ([privacy_bridge.rs](../src-tauri/src/privacy_bridge.rs)), secrets and Luhn-validated card numbers are irreversibly redacted, images are blocked from leaving the Mac, and emails, phone numbers, paths, and names are swapped for request-scoped tokens (`[B<32hex>_PERSON_1]`) restored inline across chunk boundaries by `StreamRestorer`. For Tinfoil, the Go sidecar ([confidential/main.go](../src-tauri/confidential/main.go)) verifies the enclave attestation document over TLS before Rust ever sends prompt bytes over stdin.
3. **Scoped MCP server with shadow calibration ([seal.rs](../src-tauri/src/seal.rs), [transport.rs](../src-tauri/src/transport.rs)):** External agents connect to Beside over MCP (`2025-06-18`) via a local stdio relay (`beside --mcp`) talking to `.beside/agent.sock` (64 KiB frame cap, revocable SHA-256-hashed token per agent). Each agent has explicit section allowlists (`sections` and `shareMemories`) checked both before and after inference, and every read is written to the audit log.

For `beside_answer` (letting Beside answer low-stakes preference questions for an agent without interrupting you), Beside refuses to act autonomously on a cold start. Every call hashes the agent's policy scope and checks historical shadow trials where Beside's prediction was later graded against your real answer, computing a Laplace-smoothed confidence estimate:

$$\text{confidence} = \frac{1 + \text{matches}}{2 + \text{trials}}$$

Beside only replies autonomously when `trials >= 20`, `confidence >= agent.threshold`, and the predicted option matches one of the explicit candidate options. Otherwise it queues the question for you to answer.

---

## 6. Tradeoffs and Current Limitations

A few real limitations of the current architecture are worth stating plainly:

- **Fixed 192-dim JL projection:** Projecting 768-dim EmbeddingGemma vectors down to 192 dimensions keeps `sqlite-vec` compact and lets Apple NL and EmbeddingGemma share one table schema, at the cost of a small amount of fine-grained recall compared to storing full 768-dim vectors. In practice, pairing it with FTS5 BM25 via RRF covers most exact-match misses.
- **No dynamic loop depth on Inkling:** Inkling 2 Mini's 3x recurrent loop is baked into the GGUF compute graph, so local adaptive effort currently scales output token budgets rather than dynamically adjusting loop count per query.
- **Local holdout grading noise:** Holdout evaluation for candidate preferences runs against a local model rubric rather than human labels. Requiring zero regressions before promotion prevents obvious drift, though noisy grading can still make promotion conservative.
- **Visibility depends on macOS APIs:** Screen grounding and on-screen pointing are only as good as what an app exposes through `ScreenCaptureKit`, Vision OCR, and Accessibility. Custom-drawn canvases and non-standard web UIs still have weaker element boxes than native AppKit views.
- **Cold-start calibration for autonomous agent replies:** Requiring 20+ reviewed shadow trials per policy scope before `beside_answer` goes autonomous keeps false positives rare, but means most users will stick to read-only MCP memory sharing (`beside_recall`) at first.
