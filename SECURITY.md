# Security

Report a suspected vulnerability privately through [GitHub Security Advisories](https://github.com/pranavdulepet/beside/security/advisories/new). Include the Beside and macOS versions, the feature involved, and the effect you observed. Use sample data and keep notebook files, screenshots of private conversations, API keys and Keychain entries out of reports.

## What Beside protects

The working database uses SQLCipher with a notebook-specific key held in macOS Keychain. It holds saved screen passages and previews, imported Notes and Mail, search indexes, floating chats and access records. Model provider credentials also use Keychain. Screen observation requires permission and can be paused from the menu bar. Beside verifies its recommended model downloads against pinned hashes. [Storage and retention](docs/guide.md#where-your-data-lives)

A person or process with access to the files in your account can read the Markdown notebook, optional screen journals, saved meeting recordings and exported ZIPs. Removing an import or forgetting a screen cleans up tracked evidence in the local floating chats. Copies in previous exports, backups, connected tools or a provider’s service have their own retention policies. The local deletion checks cover Beside’s managed records. They do not establish forensic erasure from the disk.

**Network boundaries.** Local inference uses the bundled runtime or a loopback model server. When cloud answers are enabled, the provider can receive the submitted question, eligible memories and allowed screen context. Imported Notes and Mail and local folder contents are excluded as sources for that path. An allowed screen can itself display personal text. Optional masking recognizes certain identifiers and credentials. The surrounding text remains visible to the provider. The confidential provider uses a separate, attested remote connection. Public search can transmit terms and public result URLs. Optional destination forecasts send rounded airport coordinates. Model and catalog downloads also contact external services. [Provider and tool boundaries](docs/architecture.md#storage-forgetting-and-sharing) · [User controls](docs/guide.md#models-web-search-and-cloud-sharing)

**Connected agents.** The MCP relay uses a local Unix socket or an authenticated loopback HTTP endpoint. Requests have size limits and each agent has a revocable credential and a permitted set of profile sections. The notebook records reads of content. After a client receives context, its own settings govern further sharing.

**Automatic learning.** From 1.4.23, background reflection, grading and skill writing use an on-device model, including when a cloud key or ChatGPT plan is connected. If you use an external loopback server, you control how that server processes requests. A notebook conversation or reading you start can still use its selected provider. In 1.4.21 and 1.4.22 a saved key could receive filtered examples during idle learning. Upgrade to close that path. [Notebook reading](src-tauri/src/engine.rs) · [Choosing what to share](docs/guide.md#models-web-search-and-cloud-sharing)

## Release review

The 1.4.20 maintainer review covered notebook and export permissions, source deletion, cloud and search requests, model downloads, the local agent endpoint, webview policy and Mac packaging. On November 28, 2026, npm audit returned zero dependency findings. RustSec returned zero entries in its vulnerability category and six warnings. Chrono, which ships on Mac, had a maintenance warning. The other five warnings concerned packages outside the Apple silicon build, including a GLib unsoundness advisory. Gitleaks found no recognized credentials in the public source tree. [GLib advisory](https://github.com/advisories/GHSA-wrw7-89jp-8q8g)

On November 28, 2026, `govulncheck` reported no known reachable vulnerabilities in the confidential helper built with Go 1.26.11.

To repeat the dependency checks, run `npm audit` and `cargo audit --file src-tauri/Cargo.lock` with a current advisory database. From `src-tauri/confidential`, run `govulncheck ./...` for Go code reachable from the confidential helper. Run `gitleaks dir . --redact` on a clean source checkout to scan for recognizable credentials. The [development guide](docs/development.md) covers the app tests and package verification.

This was an internal review. Its scope excludes independent penetration testing, model weights and an upstream source audit of the bundled llama.cpp runtime. The Mac download is community-signed (ad hoc) and has no Apple notarization. Each release includes SHA-256 checksums for its archives. [Changes since the review](https://github.com/pranavdulepet/beside/compare/mac-1.4.20...mac-1.4.23) · [Latest release and checksums](https://github.com/pranavdulepet/beside/releases/latest) · [First launch](docs/guide.md#first-launch)
