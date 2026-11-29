# Security

Report a vulnerability privately. Include your Beside and macOS versions and steps to reproduce with sample data — keep private conversations, screenshots, API keys, and Keychain entries out of the report. [Report a vulnerability](https://github.com/pranavdulepet/beside/security/advisories/new)

## Data boundaries

```mermaid
flowchart LR
    subgraph Mac["On your Mac · Local by default"]
        DB["`SQLCipher DB
        Keychain 32-byte key
        Screens, Notes, Mail, Chats`"]
        MD["`Plain Markdown
        ~/Beside/scroll & desk
        Preferences & Skills`"]
        Local["`Loopback llama-server
        Per-launch random key`"]
        DB --> Local
        MD --> Local
    end

    subgraph Opt["Optional outbound paths · Explicitly enabled"]
        Cloud["`Cloud Provider
        Mandatory secret/card redaction
        + optional PII masking`"]
        TEE["`Tinfoil Enclave
        Verified attestation
        before prompt send`"]
        Web["`Public Web & Weather
        Query terms or rounded
        airport coords only`"]
        MCP["`Connected Local Tools
        Revocable token, chosen
        sections, logged reads`"]
    end

    MD -. "Permitted screen & profile" .-> Cloud
    MD -. "Attested helper" .-> TEE
    Local -. "Public queries only" .-> Web
    MD -. "Unix socket / loopback MCP" .-> MCP
```

## On your Mac

Beside encrypts screen history, imported Notes and Mail, search indexes, floating chats, and agent access records with SQLCipher. Each notebook has a 32-byte key stored in macOS Keychain, alongside any provider credentials. Your Markdown profile (`scroll/` and `desk/`), optional daily screen journals, meeting recordings, and ZIP exports are ordinary readable files. [Storage and retention](docs/guide.md#where-your-data-lives)

Forgetting a screen or removing a Notes or Mail import transactionally clears replies and follow-ups tied to it in the database (including uncited passages sent to the model). Your own questions, independent replies, and quotes backed by another surviving source stay. Backups, exports, and copies already shared with another app keep their own lifetimes.

## What can leave

- **Background learning:** Always runs on-device. If no local model is ready, background learning waits. The scheduler has no access to cloud provider transports.
- **Optional cloud replies:** When enabled, the floating assistant can send your question, eligible profile memories, and permitted screen content. Imported Notes and Mail, Messages drafts, local folder contents, and the open-window inventory stay local. Mandatory redaction strips recognized API/private keys and Luhn-validated payment card numbers; optional masking swaps recognized names, emails, phone numbers, and home paths for per-request aliases and keeps images on your Mac (note that surrounding text can still identify a person or project). **Tinfoil** verifies remote router attestation in an isolated helper process before accepting any prompt. [Sharing controls](docs/guide.md#models-web-search-and-cloud-sharing)
- **Web search, weather, and downloads:** Public web lookups send search terms (and may fetch a public result URL). Destination weather sends rounded airport coordinates to Open-Meteo while your packing list stays local. Model downloads contact their publishers and verify pinned SHA-256 digests.
- **Update checks:** Beside makes an unauthenticated GET to GitHub’s public release metadata at startup and every 12 hours, with no notebook data or identifiers. Choosing the update menu item opens the release ZIP in your browser; Beside never auto-executes downloaded binaries.
- **Connected agents:** Each tool connects over a local Unix socket or authenticated loopback HTTP with a revocable token, scoped section permissions, and logged reads. Once shared, the receiving app controls its own copy. [Agent access](docs/architecture.md#storage-forgetting-and-sharing)

## Verification & scope

To reproduce dependency, secret, and transport checks on a clean checkout:

```sh
npm audit
cargo audit --file src-tauri/Cargo.lock
(cd src-tauri/confidential && govulncheck ./...)
gitleaks dir . --redact
```

Automated loopback tests also verify cloud consent enforcement, mandatory redaction vs. optional masking, and source-forgetting boundaries ([test instructions](docs/development.md)). Independent penetration testing, upstream `llama.cpp` internals, and third-party model weights are outside the project’s audit scope.

The Mac release download is ad-hoc signed without Apple notarization and publishes SHA-256 checksums for every asset. [Download and checksums](https://github.com/pranavdulepet/beside/releases/latest) · [First launch](docs/guide.md#first-launch)
