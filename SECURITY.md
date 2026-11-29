# Security

Report a vulnerability privately. Include your Beside and macOS versions and steps to reproduce it with sample data. Keep private conversations, screenshots, API keys and Keychain entries out of the report. [Report a vulnerability](https://github.com/pranavdulepet/beside/security/advisories/new)

## On your Mac

Beside encrypts screen history, imported Notes and Mail, search indexes, floating chats and access records with SQLCipher. Each notebook has its own key in macOS Keychain. Provider credentials also live in Keychain. The Markdown notebook, optional screen journals, meeting recordings and exports are readable files. [Storage and retention](docs/guide.md#where-your-data-lives)

Forgetting a screen or removing an import clears replies that depended on it, including follow-ups. Your questions and independent replies stay. An older reply saved without a source ID or identifiable quote can’t always be traced back to the import. Backups, exports and copies already shared with another app have their own lifetimes. Beside removes its records at the application level.

## What can leave

- **Models.** Automatic learning uses an on-device model. If none is ready, learning waits. A conversation or notebook reading you start can use your chosen cloud provider. If you connect a local server, you control how it handles requests.
- **Cloud answers.** The floating assistant can send your question, eligible memories and permitted screen content. Imported Notes and Mail, Messages drafts and folder contents stay out of that route. Personal text visible on an allowed screen can still be sent. Optional masking replaces recognized identifiers. The provider sees the surrounding text. Beside verifies the Tinfoil router’s attestation before sending a prompt. [Sharing controls](docs/guide.md#models-web-search-and-cloud-sharing)
- **Other services.** Public search sends query terms and can fetch a public result URL. Weather lookups send rounded airport coordinates. Model downloads and catalog checks contact their publishers. Beside verifies recommended downloads against pinned hashes.
- **App update notices.** Beside makes an unauthenticated request to GitHub's public release metadata at startup and every 12 hours. The request carries no notebook data or account identifier. Choosing the menu item opens the official Mac download in your browser. You replace the app yourself.
- **Connected agents.** Each agent uses a revocable credential on a local socket or authenticated loopback connection. You choose its access. Beside logs reads. The receiving app controls what happens to its copy. [Agent access](docs/architecture.md#storage-forgetting-and-sharing)

## Checks and limits

The maintainer checked the current dependencies and public source on November 28, 2026. npm and RustSec reported no known vulnerabilities, and Go’s scanner found none reachable in the confidential helper. RustSec also reported six warnings. One concerns maintenance of Chrono, which ships on Mac. The other five concern packages outside the Mac build. Gitleaks found no recognized credentials in the source tree. [GLib advisory](https://github.com/advisories/GHSA-wrw7-89jp-8q8g)

To repeat the checks, run `npm audit`, `cargo audit --file src-tauri/Cargo.lock` and `gitleaks dir . --redact` in a clean checkout. Run `govulncheck ./...` from `src-tauri/confidential`. The review covered Beside’s storage, sharing and packaging. Independent penetration testing, model weights and the upstream llama.cpp source were outside its scope. [Test instructions](docs/development.md)

The Mac download is signed ad hoc and has no Apple notarization. Release assets include SHA-256 checksums. [Download and checksums](https://github.com/pranavdulepet/beside/releases/latest) · [First launch](docs/guide.md#first-launch)
