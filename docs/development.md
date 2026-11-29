# Build Beside from source

## Run the desktop app

Start on an Apple Silicon Mac running macOS 14 or later. Install rustup for the pinned Rust toolchain, Node.js 22.12 or later, npm, Go 1.26.11 or later (automatic toolchain selection is supported), and the Xcode command line tools. The runtime setup verifies the pinned upstream llama.cpp archive. You can pass a previously downloaded archive as its first argument to restore llama.cpp offline. Building the confidential helper offline also requires its Go modules and toolchain to have been cached.

```sh
git clone https://github.com/pranavdulepet/beside.git
cd beside
scripts/prepare-runtime.sh
npm ci
npm run desktop
```

The desktop shell is Tauri. Vite serves the React interface during development. The native app provides screen access, storage and inference.

Follow a shortcut, a background observation or a memory correction through the running app in the [architecture guide](architecture.md).

## Where to look

| Area | Entry points |
| --- | --- |
| Floating sheet and voice gesture | [React sheet](../src/Activity.tsx), [native capture](../src-tauri/activity.m), [speech input](../src-tauri/voice.m) |
| Evidence and retrieval | [Activity index](../src-tauri/src/activity.rs), [related passages and saved lists](../src-tauri/src/activity/), [file search](../src-tauri/src/activity_files.rs) |
| Model and tool selection | [Conversation](../src-tauri/src/conversation.rs), [notebook tools](../src-tauri/src/desk_tools.rs), [local runtime](../src-tauri/src/bundled.rs) |
| Memory and ownership | [Store](../src-tauri/src/store.rs), [memory](../src-tauri/src/memory.rs), [agent access](../src-tauri/src/agent_link.rs) |
| Tests | [Browser workflows](../tests/notebook.spec.ts) and Rust tests alongside their modules |

Beside uses Apple’s native on-device embeddings by default, and offers a one-click **EmbeddingGemma 300M** install in **Settings → Model → On-device** for dense semantic recall. To instead use an embedding model you already have in Ollama, start Beside with `BESIDE_OLLAMA_EMBED_MODEL=name:tag` in its environment. The idle worker reads the local manifest, verifies the GGUF blob and builds the new index. Inference runs inside the bundled, offline llama.cpp runtime on loopback. Model tags from remote registries are unsupported. Set `BRAVE_API_KEY` in the app’s environment to enable Brave as a web search fallback.

## Run the checks

```sh
npm run build
(cd src-tauri/confidential && go test -mod=readonly ./...)
cargo test --locked --manifest-path src-tauri/Cargo.toml
cargo build --locked --manifest-path src-tauri/Cargo.toml
# The browser suite uses the packaged archive and the model described below.
scripts/release.sh
npm run test:ui
```

The browser suite uses Google Chrome, an installed Ollama `llama3.2:3b` model and temporary notebooks. These additional native checks exercise the agent endpoint, cloud masking against a loopback server, and two public services. The public checks send a general search or verify attestation without submitting a notebook prompt.

```sh
cd src-tauri
cargo test --locked checks::agent_over_http -- --ignored
cargo test --locked providers::router_contract -- --ignored
cargo test --locked keyless_public_search -- --ignored
cargo test --locked verify_real_attestation -- --ignored
```

To check dense retrieval with weights already on your Mac, run `BESIDE_OLLAMA_EMBED_MODEL=name:tag cargo test --locked installed_embedding_weights -- --ignored` from `src-tauri/` using an installed model tag.

To exercise the publisher download in the browser suite, set `BESIDE_TEST_MODEL_DOWNLOAD=1`. This optional test downloads the strongest supported tier that fits the available RAM and storage from Hugging Face and removes its temporary notebook and weights afterward. On repeat runs, set `BESIDE_TEST_GGUF_PREFIX` to an existing GGUF with the same filename to reuse its leading bytes. The test still interrupts a real transfer, resumes it from the publisher, verifies the full digest and runs an inference.

For the local activity walkthrough, place the pinned Inkling model and optional vision projector in the ignored `release/` directory as `Inkling-2-Mini-UD-IQ3_XXS.gguf` and `mmproj-F16.gguf`. Run `BESIDE_TEST_INKLING=1 npm run test:ui -- -g 'ask anywhere remembers'` with both files to exercise OCR, visual inference, corrections, and forgetting against the Rust backend. The test uses a synthetic window and never needs permission to inspect your screen.

The weekend walkthrough is opt-in. With the local model and browser prerequisites above, run `BESIDE_LIVE_SEARCH=1 npm run test:ui -- -g 'a weekend plan'`. It creates a synthetic notebook, searches public listings through public web search, checks the source and memory mark, retires the preference, and reopens the notebook. Results vary with the date and available listings.

To measure a saved-line lookup on a real Mac, compile the native check with `swiftc -parse-as-library tests/recall-latency.swift -o /tmp/beside-recall-latency`. Tuck the assistant, activate another app, and run the binary with a local JSON example on standard input containing `question`, `answer`, and `quote`. The check submits one question to the open notebook. It times shortcut focus, Return acknowledgement, the new reply, and a window capture in which local OCR verifies the question, answer, and exact line. The pixel time is an upper bound. OCR processing time is excluded.

## Package and distribute

For repeated installs on your own Mac, build the app and run `scripts/install-local.sh`. It signs the bundle with your Apple Development identity and keeps the app at `~/Applications/Beside.app`. When upgrading an older installation, the installer keeps its former executable path available for connected agents. It verifies each update against the installed signature’s designated requirement before replacing the bundle. The first switch from an ad-hoc build can require a fresh macOS grant. Use this same install path and identity for subsequent updates.

To make and verify the distributable bundle and the website download, run `scripts/release.sh`. The standalone landing page is `website/index.html`. It loads its fonts and paper locally. On disk and on localhost the download uses the adjacent Mac archive. The public page links to the latest release. GitHub Pages deploys the website from `main` through the Pages workflow.

To distribute with Apple notarization, set `BESIDE_SIGN_IDENTITY` to the Developer ID Application identity and `BESIDE_NOTARY_PROFILE` to its Keychain notarytool profile before running `scripts/release.sh`. The script signs the embedded runtime, submits the app, staples the ticket, and verifies the extracted archive. With neither variable set, it builds an ad-hoc signed copy. A successful `codesign --verify --deep --strict` validates that bundle’s signature and sealed content. A Developer ID signature and Apple notarization are separate distribution checks. The first-launch guide explains what to expect from the community download. [First launch](guide.md#first-launch)

The redistributable source archive is built by `python3 scripts/source-archive.py` and written to `release/Beside-source.zip`. The release script runs this step automatically. Run it from a clean checkout at the release commit. The packager uses the tracked file list and reads the files from the working tree. It adds a file inventory for offline repackaging.

## Publishing a signed model list

Official builds include the model list and its verification key under `catalog/`. They check the signed manifest on `main` weekly while idle. To update it, increment the revision in `catalog/payload.json`, run `swift scripts/sign-catalog.swift catalog/payload.json catalog/models.json` on the release Mac, review the changes and publish the signed manifest to `main`. The signing key lives in macOS Keychain. A publisher may set `BESIDE_CATALOG_URL` to its HTTPS manifest URL and `BESIDE_CATALOG_PUBLIC_KEY` to its base64-encoded 32-byte Ed25519 public key at compile time. The envelope contains `payload` and `signature`, both standard base64. Sign the exact UTF-8 JSON payload bytes. The payload contains an integer `revision` above 1 and an ordered `models` array of Ollama `name` and byte-size `bytes` records. The app rejects invalid signatures and older revisions. Users can disable weekly checks. Models download only on request.

## Evaluate retrieval

The native tests cover source permissions, forgetting, and retrieval after an upgrade. To evaluate ranking on an independent corpus, build the debug binary and run the following command with the original [BEIR SciFact archive](https://public.ukp.informatik.tu-darmstadt.de/thakur/BEIR/datasets/scifact.zip).

```sh
python3 scripts/eval-retrieval.py /path/to/scifact.zip
```

The runner verifies the archive digest, imports 5,183 public documents into a temporary notebook and scores all 300 judged queries. It compares SQLite BM25 with the actual assistant retriever before and after local indexing. It reports the first five results and checks that every document was indexed. Scores describe document ranking. The product tests separately exercise the first answer, citation, source access and deletion.

| Retriever | nDCG@5 | Recall@5 |
| --- | ---: | ---: |
| SQLite BM25 | 0.6602 | 0.7443 |
| Beside text index | 0.6771 | 0.7553 |
| Beside with EmbeddingGemma 300M | 0.6789 | 0.7569 |
| BGE small English v1.5, run locally on the same documents | 0.6853 | 0.7590 |

Beside’s dense run used the bundled runtime and pinned Q8 weights. It put a supporting document in the first five results on 232 of 300 questions. BGE small did so on 234. The BGE test used titles and bodies, the publisher’s query instruction, normalized CLS vectors and exact cosine ranking.

For an external reference, BAAI reports 0.7197 nDCG@5 and 0.8154 recall@5 for its dedicated BGE base English v1.5 retriever on the SciFact test split. Beside scored below it on both measures. The BGE figures come from the publisher’s evaluation setup. [BAAI’s SciFact results](https://huggingface.co/BAAI/bge-base-en-v1.5/blob/main/README.md)

On the 470 answerable questions in LongMemEval-S, Beside’s text retriever found every supporting conversation in its first five results for 404 questions. SQLite BM25 found them for 400 using the same histories. Questions that needed several conversations were harder. Beside found all the evidence for 88 of those 121 questions. This measures retrieval before embedding and answer generation. The evaluation archive includes the runner, corpus digest and per-question results. [LongMemEval](https://github.com/xiaowu0162/LongMemEval) · [Download the evaluation](https://github.com/pranavdulepet/beside/releases/download/mac-1.4.20/Beside-retrieval-evaluation.zip)

For an end-to-end check, pass an installed Inkling GGUF to the following command. It asks the floating assistant about a disposable workshop handover using Notes, Mail, screen history and a mix of sources. It also checks a missing detail and two contradictory notes. Each result includes the actual reply, cited sources and time to first words.

The [release evaluation](https://github.com/pranavdulepet/beside/releases/download/mac-1.4.20/Beside-retrieval-evaluation.zip) also includes Inkling’s full replies to independently selected LongMemEval questions, manual grades against the authors’ answers, and ten cases where a proactive suggestion should appear or stay quiet.

```sh
python3 scripts/eval-companion.py --model /path/to/Inkling.gguf
```
