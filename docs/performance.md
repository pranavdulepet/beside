# Beside performance

Beside runs local retrieval and generation on Apple silicon. Raw numbers mean little without a reference point, so each section below pairs Beside’s measurements with plain baselines and explains what is strong and where it still falls short.

**Test setup:** Local **Inkling 2 Mini** (11.7 GB IQ3_XXS GGUF — a 24-layer sparse MoE looped transformer running at 48 effective layers) on a 48 GB Apple M4 Pro (macOS 26.5.2). The 8 GB (`Gemma 4 E2B`) and 16 GB (`Gemma 4 12B`) tiers are not timed here yet.

---

## Retrieval quality: finding the right memory

Retrieval is the foundation of a personal assistant: if search misses the right note or past chat, even a frontier model cannot answer accurately.

### 1. Multi-session personal memory (LongMemEval-S, 470 questions)

[LongMemEval](https://github.com/xiaowu0162/LongMemEval) tests whether a system can find **every** supporting conversation hidden inside dozens of past chat sessions. A question only counts as a hit if **all** required sessions appear in the top 5 results.

```mermaid
xychart-beta
    title "LongMemEval-S Top-5 All-Support Recall by Category (%)"
    x-axis ["Single User", "Single Asst", "Fact Updates", "Preferences", "Temporal", "Multi-Session"]
    y-axis "All Supporting Sessions in Top 5 (%)" 0 --> 100
    bar [100.0, 100.0, 98.6, 83.3, 78.7, 72.7]
```

| Question type | Questions | Beside hybrid | SQLite BM25 baseline | Takeaway |
| --- | ---: | ---: | ---: | --- |
| Single-session user facts | 64 | **100.0%** (64/64) | 100.0% (64/64) | Ceiling |
| Single-session assistant facts | 56 | **100.0%** (56/56) | 100.0% (56/56) | Ceiling |
| Knowledge updates (changed facts) | 72 | **98.6%** (71/72) | 98.6% (71/72) | Near ceiling |
| User preferences | 30 | **83.3%** (25/30) | 83.3% (25/30) | Solid |
| Temporal reasoning | 127 | **78.7%** (100/127) | 78.0% (99/127) | Slight edge over BM25 |
| Multi-session synthesis | 121 | **72.7%** (88/121) | 70.2% (85/121) | Hardest split (33 misses) |
| **Overall** | **470** | **86.0% (404/470)** | **85.1% (400/470)** | **+4 wins, 0 losses** |

- **What is good:** Single-session recall and updated facts sit at 98.6–100%, and hybrid fusion beats keyword-only BM25 without a single regression (4 wins, 0 losses).
- **What is weak:** Multi-session questions that spread pieces of an answer across three or more loosely phrased chats (72.7%). Single-pass local retrieval still misses at least one session on roughly a quarter of those queries.

### 2. Out-of-domain scientific search (BEIR SciFact, 300 claims over 5,183 papers)

[BEIR SciFact](https://public.ukp.informatik.tu-darmstadt.de/thakur/BEIR/datasets/scifact.zip) is an independent academic retrieval benchmark. We score **Hit@1**: putting a relevant paper at **rank #1** out of 5,183 scientific abstracts (rank #2 gets zero credit).

```mermaid
xychart-beta
    title "BEIR SciFact Rank-1 Accuracy (Hit@1 out of 300 claims, %)"
    x-axis ["SQLite BM25", "Beside Default", "Beside + EmbGemma", "bge-small"]
    y-axis "Hit@1 (%)" 50 --> 65
    bar [55.7, 59.0, 59.3, 60.7]
```

| Retriever | Rank #1 hits (of 300) | Hit@1 | Extra download |
| --- | ---: | ---: | --- |
| SQLite FTS5 BM25 (keyword-only baseline) | 167 | 55.7% | None |
| **Beside immediate** (FTS5 + Apple NL 192-dim JL) | **177** | **59.0%** (+3.3 pts) | None |
| **Beside indexed** (FTS5 + EmbeddingGemma 300M Q8) | **178** | **59.3%** (+3.7 pts) | 334 MB |
| Dedicated dense retriever (`bge-small-en-v1.5`, PyTorch control) | 182 | 60.7% | Dedicated neural model |

- **How to read this:** On SciFact, keyword BM25 is already a strong baseline (exact terminology and gene names matter), and dedicated single-encoder neural retrievers like `bge-small-en-v1.5` represent the practical ceiling without a heavy cross-encoder reranker.
- **What is good:** Beside’s zero-download default closes **two-thirds of the gap** between raw keyword search and `bge-small`. Adding optional `EmbeddingGemma 300M` lands within **1.3 percentage points** of `bge-small` (178 vs. 182) inside encrypted SQLite.
- **Trade-off:** On technical text with strong lexical overlap, `EmbeddingGemma 300M` only adds one extra Rank #1 hit over Beside’s built-in Apple encoder; its bigger value shows up on paraphrased everyday notes where wording differs from the question.

---

## How often did it get the answer right?

### End-to-end LongMemEval-S spot-checks (local Inkling 2 Mini)

We evaluated the full local pipeline on two stratified 14-question LongMemEval-S subsets (two questions from each of the seven categories: 12 answerable + 2 unanswerable abstentions) against an empty-notebook control. Replies were graded by Codex against the dataset’s reference answers and preference criteria.

| Evaluation set | Answerable right | Missing info declined | Overall accuracy | Supporting source shown |
| --- | ---: | ---: | ---: | ---: |
| **Beside + saved history (comparison set)** | **10 / 12** (83.3%) | **2 / 2** | **12 / 14 (85.7%)** | 8 / 12 |
| Empty notebook control (same questions) | 0 / 12 (0.0%) | 2 / 2 | 2 / 14 (14.3%) | 0 / 12 |
| **Beside + saved history (separate dev set)** | **7 / 12** (58.3%) | **2 / 2** | **9 / 14 (64.3%)** | 11 / 12 |

- **Reference range (what is good vs. bad):** On full LongMemEval-S (500 questions), feeding raw chat logs straight into cloud **GPT-4o** scores around **~60%**, while dedicated cloud memory pipelines such as **Zep** typically land around **~64–71%** depending on the reader model and judge.
- **Honest scope:** 14 questions per set is a small spot-check, not the full 500-question benchmark, and one comparison failure guided a retrieval fix (making the 12/14 run a regression check rather than a blind benchmark). The meaningful signal is that a **local 11.7 GB 3-bit model** paired with Beside’s retrieval lands squarely in the **~64–86%** range on real multi-session histories — versus **0/12** without the notebook.
- **Real misses:** On the comparison set, Inkling missed a preference for medical-imaging research, rounded a 7-to-10-day span to “about two weeks,” and omitted a source link on one correct store-discount reply. On the dev set, one miss quoted “on your 18th birthday” yet still stated the age was unknown.

### Grounding, multi-source & proactive checks

| Suite | Result | What it verifies |
| --- | ---: | --- |
| **Workshop multi-source checks** | **6 / 6 (100%)** | Correct answers and source attribution across Apple Notes, Mail exports, screen text, mixed sources, missing keyholder abstention, and flagging conflicting undated records. |
| **Targeted ownership & temporal checks** | **5 / 5 (100%)** | Superseding corrected inventory counts, ignoring a neighbor’s count, out-of-order dated updates, historical “as of” counts, and abstaining when location is unknown. |
| **Proactive menu-bar suggestions** | **4 / 5 recall · 5 / 5 quiet (0% false positives)** | Surfacing the matching saved note on relevant captured screens while staying completely silent on all five unrelated screens. Missed one pantry note. |

For proactive desktop help, **0% false positives** matters more than 100% recall — noisy menu-bar nudges make people disable suggestions immediately.

---

## How long does an answer take?

| Task | Time to first words | Complete answer | How it feels |
| --- | ---: | ---: | --- |
| **Exact line from a saved screen** *(deterministic, no LLM)* | — | **48–50 ms** | Instant (below ~100 ms perception threshold) |
| **Single saved note** *(warm local Inkling)* | **3.4 s** | **3.9 s** | Fast for local 48-effective-layer inference |
| **Workshop multi-source checks** *(6 warm cases)* | **2.8–4.4 s** | **3.9–6.4 s** | Interactive for everyday desk lookups |
| **Long multi-session history** *(14 cold-process runs)* | **12.1 s** median | **14.9 s** median *(47.6 s max)* | Noticeably slow when cold + long transcripts |

- **What is good:** Exact screen quotes land in ~50 ms without touching the model, and warm single-note/multi-source lookups finish in 4–6 seconds locally.
- **What is slow:** Cold multi-session queries take 12–15 seconds median (up to 47.6 s worst case). Each LongMemEval test spawns a fresh notebook and model process and runs Inkling’s 3× looped layers over long retrieved conversation logs. During normal interactive use, Beside keeps the local server warm and prefills the static system prompt while you type to avoid that cold penalty.

[Answers and timings](https://github.com/pranavdulepet/beside/releases/download/mac-1.4.24/Beside-answer-evaluation.zip) · [Comparison data and scoring](https://github.com/pranavdulepet/beside/releases/download/mac-1.4.24/Beside-evaluation-comparisons.zip) · [Run the checks](development.md#evaluate-retrieval)
