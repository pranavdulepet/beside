# How Beside Works

Most desktop AI tools sit in a browser tab or a separate chat window. Because of that, they do not know what you were looking at a few minutes ago, and they tend to ask for the same preferences every time you start a new conversation. On top of that, users usually have to choose between sending screen context and notes to a cloud API or running a local model that is slow to start and loses track of long conversations.

Beside is built for Apple silicon Macs to handle this locally by default. Pressing **⌥⇧Space** in any app opens a small floating sheet that can read the current window or pull from earlier screens and notes. Over time, Beside stores preferences and personal context in plain files on your Mac, and other tools like Claude Code, Codex, and Cursor can read selected sections of that memory locally over MCP.

This document explains how Beside is put together, why the memory and local inference layers are structured this way, and where the current design still has limitations.

## System overview

Beside is a Tauri v2 desktop app divided into three parts:

```text
React + Vite UI (src/)
  Floating sheet (⌥⇧Space): quick questions, screen pointers, voice, suggestions
  Notebook window: Memory, Connections, Chat, Settings
            |  single Tauri command + streaming events
            v
Rust Core (src-tauri/src/)
  Storage: SQLCipher moments.db, macOS Keychain, local Git-backed Markdown
  Memory and retrieval: five context layers, FTS5 + sqlite-vec search, idle compaction
  Inference and tools: bundled llama-server, Ollama/LM Studio/MLX, optional cloud + privacy bridge
  MCP server: local Unix socket relay and scoped agent tokens
            |  C FFI (static library)
            v
Objective-C macOS Bridges (src-tauri/*.m)
  ScreenCaptureKit, Vision OCR, Accessibility tree and overlay, SFSpeechRecognizer, EventKit, NaturalLanguage
```

The frontend only renders the UI and streams updates from Tauri events. Rust handles database locking, encryption keys, retrieval, prompt construction, sidecar processes, and privacy checks. Seven small Objective-C files call Apple frameworks directly through C FFI so screen capture, OCR, Accessibility reads, voice input, and calendar lookup do not rely on external scripts.

New notebooks live in `~/Beside`. Earlier notebooks open in their original folder with their original Keychain entry. When both exist, Notebook Settings can switch between them without merging their histories. Operational state (screen history, search indexes, floating chats, and audit logs) lives in `.beside/moments.db`, which is encrypted with SQLCipher using a 32-byte key stored in macOS Keychain. Approved preferences and memories are mirrored to plain Markdown under `scroll/` (tracked in a local Git repository with hooks disabled) and `desk/`, so everything stays readable and editable outside the app.

## Memory and retrieval

Putting all context into a single vector store or summarizing old turns with an LLM causes two issues in practice. Vector search by itself misses exact filenames, error codes, and proper nouns. Summarization causes drift over time because once a model paraphrases a constraint, number, or preference slightly wrong, later turns treat that summary as ground truth.

Instead, Beside separates context into five layers based on how long each piece of information should last and how strictly it needs to be verified.

### Ephemeral screen context

When screen memory is enabled, a background loop ([activity.rs](../src-tauri/src/activity.rs)) polls the frontmost window roughly every 250 ms using `ScreenCaptureKit`, Apple Vision OCR, and the Accessibility tree. When the active window changes, it captures immediately and schedules one follow-up capture 550 ms later so editors and browsers have time to finish rendering. While you stay in the same window, capture slows down to once every 5 seconds.

When you ask a question, Beside skips running synchronous OCR if the most recent capture is less than 15 seconds old. This keeps OCR out of the critical path for time-to-first-token (TTFT). In **Only when I ask** mode, the snapshot captured on `⌥⇧Space` is held in RAM for up to 10 minutes and is never written to SQLite.

### Hybrid episodic search

Saved screen passages and imported Apple Notes or Mail messages are indexed in both SQLite FTS5 (`porter unicode61`, with weights of 4 for title and 1 for body) and a `sqlite-vec` (`vec0`) table storing 192-dimensional `f32` vectors partitioned by embedding space.

At query time, Beside runs lexical search (BM25) and vector nearest-neighbor search (`k = 64`, L2 distance below `0.78`), then merges the top 16 results from each list using Reciprocal Rank Fusion ([activity/vectors.rs](../src-tauri/src/activity/vectors.rs)):

$$
\mathrm{score}(i) = \sum_{L \in \{\mathrm{lexical},\, \mathrm{semantic}\}} \frac{1}{61 + \mathrm{rank}_L(i)}
$$

where $\mathrm{rank}_L(i)$ is the zero-based position of passage $i$ in list $L$.

By default, Beside uses Apple's built-in `NaturalLanguage` sentence embeddings so search works without downloading an extra model. If a user installs **EmbeddingGemma 300M** (`Q8_0`, 334 MB) in Settings, Beside runs it offline through a separate loopback `llama-server --embedding --pooling mean` process. On Apple silicon, that embedding server takes about 0.6 s to load cold and about 7 ms per warm embedding.

Because `vec0` stores fixed 192-dimensional vectors across both encoders, 768-dimensional outputs from EmbeddingGemma are compressed using a deterministic sparse Johnson-Lindenstrauss projection (three signed SplitMix64 probes per coordinate followed by L2 normalization). Foreground queries always call the embedder with `warm_only = true`. If the dense embedder is cold, Beside answers immediately using Apple's native vector partition and warms EmbeddingGemma in the background. When the Mac is idle, a background worker backfills older passages into the dense space in batches of 24 rows.

### Pointer-based compaction for long chats

Floating chats carry the eight most recent user messages and compact older turns into at most 16 pointers. Each pointer stores a turn ID, a line index, and the SHA-256 hash of that line. When a follow-up uses an earlier source-backed reply, it inherits that reply’s source IDs. On a new subject, Beside withholds unrelated source-backed replies from model history. Forgetting the source also cleans up rewrites of the original answer. [Working context](../src-tauri/src/floating_chats/task_context.rs) · [Follow-up history](../src-tauri/src/floating_chats/history.rs)

During idle compaction, the model is restricted by JSON schema to output only integer line indices (`retain: integer[]`). It cannot rewrite or paraphrase earlier messages. When a later turn loads working context, Beside looks up each line in the original encrypted turn and checks the SHA-256 hash before including it. If the user explicitly updates a value or constraint ("actually, X is now Y"), earlier pointers for that subject are retired.

### Temporal personal memory

Different facts stay valid for different lengths of time. A note about where you are today should expire quickly, a project note might be relevant for a few weeks, and a writing preference can stay relevant for months. [memory.rs](../src-tauri/src/memory.rs) assigns extracted notes to one of three scales:

| Scale | Examples | Expiry | Half-life |
| --- | --- | --- | --- |
| `moment` | "today / tomorrow I am..." | 2 days | 2 days |
| `phase` | `project/*` | 35 days | 21 days |
| `trait` | `home`, `person/*`, `preference/*` | Until superseded or closed | 120 days |

One issue with temporal notes is that retiring a newer preference should not bring back an older one. For example, if you once preferred detailed updates, later changed to three-bullet updates, and eventually closed that preference, deleting the newer note naively would reactivate the old one. To prevent this, `memory::timeline` groups notes by topic ordered by `(validFrom, learnedAt, id)` and caps every earlier note's `validUntil` at its immediate successor's `validFrom`, even if that successor is later closed.

When assembling context for a query, active memories matching the prompt are scored and truncated to the top 8:

$$
\mathrm{score} = 4v + \ln\bigl(1 + \min(d, 6)\bigr) + 2w + 0.5^{a / h}
$$

where $v$ is the token overlap with the query, $d$ is the number of distinct days the memory appeared, $w$ is its importance weight, $a$ is its age in days, and $h$ is the decay half-life for its temporal scale.

### Git-backed profile and holdout evaluation

Approved rules live in six Markdown files under `scroll/` (`deciding.md`, `writing.md`, `words.md`, `goals.md`, `facts.md`, and `people/relationships.md`). When Beside extracts candidate preferences from past conversations while the Mac is idle ([jobs.rs](../src-tauri/src/jobs.rs), [engine.rs](../src-tauri/src/engine.rs)), it splits behavioral examples into a `train` set and a held-out `test` set. Candidate rules are generated from `train` and evaluated with blind predictions on `test`, graded from 0 to 3 against what you actually wrote or chose (using a `root ::= [0-3]` GBNF grammar on local Inkling runs). A candidate update is only promoted when held-out accuracy improves without regressions.

## Local inference and caching on Apple silicon

For a shortcut-triggered assistant, latency is mostly determined by prompt prefill rather than decode speed. Decoding a short answer at 30 to 60 tokens per second feels fast once text starts appearing, whereas waiting several seconds before the first token arrives breaks the flow of using a floating panel.

Beside bundles a pinned `llama.cpp` (`b12633`, arm64 Metal) server ([bundled.rs](../src-tauri/src/bundled.rs)) bound only to `127.0.0.1` on an ephemeral port with a per-launch `0600` API key file. On Macs with 32 GB or more of memory, the default local model is **Inkling 2 Mini** (`IQ3_XXS`, 11.66 GB, with an optional 639 MB vision projector). On 16 GB Macs, it defaults to **Gemma 4 12B** (`Q4_0`, 6.98 GB). Beside also detects local Ollama (`:11434`), LM Studio (`:1234`), and MLX (`:8080`) servers.

Inkling 2 Mini uses a looped MoE architecture: 24 physical layers where layers 6 through 17 loop 3 times (48 effective layers per token), combined with hybrid state-space (`gated_delta_net`) layers. Because every uncached prompt token runs through 48 effective layers, preserving KV cache hits across turns had a much larger effect on latency than other local optimizations.

In benchmarks on an M4 Pro, four changes produced most of the speedup:

1. **Native `f16` KV cache instead of `q8_0` KV quantization.** Testing `-ctk q8_0 -ctv q8_0` regressed Turn 1 TTFT by 32% to 38% compared to native `f16` with `-fa auto` and `-c 16384`. The per-token dequantization overhead adds up across looped attention passes, and keeping `f16` also works cleanly with `llama.cpp`'s hybrid state-space checkpoint cache.
2. **Background prefix warming on `⌥⇧Space`.** As soon as the floating sheet opens, Beside runs a 1-token background prefill (`bundled::warm_prefix`) of the static companion system prompt (`COMPANION_SYSTEM + TOOL_INSTRUCTIONS`) while the user types.
3. **Keeping dynamic fields out of the system prompt.** Earlier builds placed the current minute (`current_local_time`) in the system prompt, which invalidated the KV cache every 60 seconds and kept `warm_prefix` from matching. Moving the timestamp into the per-turn user JSON payload and sharing one identical system prefix across general and screen-memory queries raised Turn 1 KV cache hit rate from 0% to 88.7% and reduced Turn 1 TTFT from 7.0 s to 1.9 s.
4. **Exact turn serialization on `/completion`.** For Inkling 2 Mini, multi-turn prompts are serialized directly to `/completion` using the exact `<|end_message|><|content_model_end_sampling|>` delimiters stored in `llama-server`'s slot cache, keeping `Thinking effort level: 0` with `<|content_text|>` seeded. This raised Turn 2 KV cache hit rate to 91.7% and prevented raw reasoning text from leaking into replies.

For optional cloud providers (ChatGPT OAuth, Claude, Gemini, OpenAI, OpenCode Zen, OpenRouter, Custom HTTPS, and Tinfoil), Beside reuses persistent `ureq::Agent` connection pools, places explicit Anthropic `cache_control` breakpoints on the system prompt, tool definitions, and prior assistant boundary, and uses cache-sticky auto tiering ([brain.rs](../src-tauri/src/brain.rs)). Standalone quick questions can route to a provider's fast tier (`claude-haiku-4-5`, `gpt-4.1-mini`, `gemini-2.5-flash`), while multi-turn threads stay pinned to a single model so prefix caches are not split across models. If the machine is offline and a local model is installed, cloud requests fall back to the local runtime.

## Tool loop, screen pointers, and suggestions

Both local and cloud models share a 2-hop tool loop ([agent_loop.rs](../src-tauri/src/agent_loop.rs)) with four tools:

- `search_web`: queries Exa first, then Brave (if configured), then DuckDuckGo. Before any query leaves the machine, `sanitize_web_query` strips emails, phone numbers, file paths, API keys, and private tokens.
- `fetch_webpage`: checks URLs with `public_url`, blocking loopback hosts, RFC 1918 private networks, `file://`, and non-HTTPS schemes.
- `search_memory`: runs the hybrid FTS5 + `sqlite-vec` search under the current `activityEpoch` and source permissions, excluding private or sensitive sources when called from a cloud model.
- `read_file`: resolves and canonicalizes paths strictly inside folders the user explicitly added.

Cloud APIs use native structured tool calls. Local models output line-oriented `[[tool:name|arg]]` directives parsed by `ToolStreamGate`. The gate only buffers output while the leading characters could still match `[[tool:`; normal text replies begin streaming on the first non-matching token. When a model emits multiple tool calls in one hop, they execute in parallel using `std::thread::scope`.

For on-screen UI guidance ([overlay.rs](../src-tauri/src/overlay.rs), [overlay.m](../src-tauri/overlay.m)), Beside captures the active window's Accessibility tree together with Vision OCR bounding boxes and records `(pid, wid, bundle, windowFrame)`. Before drawing highlights or replaying a saved step, it checks that the window identity and frame still match, clearing the overlay immediately if the user moves, switches, or closes the window.

Every turn runs under a thread-local `TurnGuard` backed by a global `AtomicU64` (`TURN_GEN`). Stopping a reply, pressing `Esc`, or starting a new question increments `TURN_GEN`, and every streaming loop checks `turn_cancelled()` on each SSE chunk so connections close right away. In the UI, incoming deltas batch into `requestAnimationFrame`, auto-scroll stops if the user scrolls up, and floating-sheet height updates step upward in non-animated 32 px increments while streaming to avoid AppKit animation jitter.

When quiet suggestions are enabled ([proactive.rs](../src-tauri/src/proactive.rs)), the background watcher compares new screen captures against saved notes, preferences, visible error lines, reply contexts, and upcoming EventKit meetings. Candidate suggestions wait until `keyboard_idle_seconds` indicates a pause in typing, expire after 4 minutes, and record dismissals for 7 days. Accepts (`+1`) and dismissals (`-1`) update a per-`(SHA-256(app), kind)` feedback score clamped to `[-8, 3]`. Candidate scores are shifted by `balance * 9`, and any `(app, kind)` pair with `balance <= -4` is suppressed.

## Privacy enforcement and MCP connections

In a desktop assistant, privacy leaks often happen through timing and concurrency bugs, such as a background request still assembling context after the user forgets a screen or turns off cloud sharing. Beside handles this in three places.

First, forgetting is transactional and epoch-fenced. Screen expiry and forgetting reconcile saved turns and invalidate derived context in the same SQL transaction. A surviving source can retain a verified quotation. Unrelated turns keep their identities. A stale window cannot save a forgotten version.

Second, cloud requests pass through `CloudGrant` verification and optional masking. Before prompt assembly, Beside snapshots `brainSettings`, `activityEpoch`, `generation`, and `sourceRevision`, and verifies all four again right before opening a network socket ([brain.rs](../src-tauri/src/brain.rs)). `cloud_input` removes open-window snapshots, private or restricted notes, and prior turns sent to a different provider. When **Mask identifying text** is enabled ([privacy_bridge.rs](../src-tauri/src/privacy_bridge.rs)), secrets and Luhn-validated card numbers are redacted, images are blocked from leaving the Mac, and emails, phone numbers, paths, and names are replaced with request-scoped tokens (`[B<32hex>_PERSON_1]`) that `StreamRestorer` restores across streaming chunk boundaries. For Tinfoil, the Go sidecar ([confidential/main.go](../src-tauri/confidential/main.go)) verifies the enclave attestation document over TLS before Rust sends the prompt over stdin.

Third, external agents connect locally over MCP (`2025-06-18`) using a stdio relay (`beside --mcp`) over `.beside/agent.sock` ([seal.rs](../src-tauri/src/seal.rs), [transport.rs](../src-tauri/src/transport.rs)). Each agent gets a revocable SHA-256-hashed token and explicit section allowlists (`sections` and `shareMemories`) checked before and after inference, and every read is logged.

For `beside_answer` (which lets Beside answer closed, low-stakes preference questions for an external agent), autonomous replies are disabled until Beside has enough evidence. Each call hashes the agent's policy scope and checks reviewed historical shadow trials where Beside's prediction was compared against what the user actually chose, using a Laplace-smoothed confidence score:

$$
\mathrm{confidence} = \frac{1 + m}{2 + n}
$$

where $m$ is the number of matches and $n$ is the number of reviewed shadow trials for that policy scope. Beside only answers autonomously when $n \ge 20$, the confidence meets the agent's threshold, and the predicted option is in the explicit candidate list. Otherwise, it queues the question for the user.

## Limitations

There are a few practical limitations in the current version:

- Projecting 768-dimensional EmbeddingGemma vectors down to 192 dimensions keeps `sqlite-vec` small and allows Apple `NaturalLanguage` and EmbeddingGemma to share one table schema, though it trades away a small amount of fine-grained semantic recall compared to storing full 768-dimensional vectors. Pairing vector search with FTS5 BM25 via RRF covers most exact-match misses.
- Inkling 2 Mini's 3x loop depth is fixed in the GGUF graph, so local adaptive effort adjusts output token budgets rather than dynamically changing how many recurrent loops run per query.
- Holdout evaluation for candidate profile rules uses a local model rubric rather than human labels. Requiring zero regressions before promotion prevents obvious mistakes, though noisy local grading can make promotion conservative.
- Screen reading and UI pointing depend on what macOS exposes through `ScreenCaptureKit`, Vision OCR, and Accessibility. Custom-drawn canvases and complex web apps still produce weaker element bounds than standard AppKit controls.
- Requiring at least 20 reviewed shadow trials per policy scope before `beside_answer` replies autonomously keeps false positives low, which also means most users start with read-only MCP memory access (`beside_recall`) before autonomous answers activate.
