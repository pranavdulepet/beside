# Beside

Beside is a personal assistant for your Mac. Press **⌥⇧Space** where you’re working to ask about the screen or something you saved. You can open the passage behind an answer and correct what Beside remembers.

[Download Beside for Mac](https://github.com/pranavdulepet/beside/releases/latest/download/Beside-macOS.zip) · [Watch Beside on a Mac](https://pranavdulepet.github.io/beside/#demo)

## What Beside does

- **Finds what you closed.** Searches recent screens, Apple Notes, Mail exports, and folders you choose so you don’t hunt for something you read earlier.
- **Helps in any app.** Tap **⌥⇧Space** to type, hold it to speak, ask where to click on screen for step-by-step pointers, or listen to a reply aloud.
- **Steps in quietly.** Shows a small menu bar dot when a matching note, error, reply draft, or upcoming meeting comes up during a pause in typing, and backs off when you dismiss it.
- **Local by default.** Background learning runs on your Mac. You can choose a cloud model for replies. Public web lookups send search terms. Beside encrypts screen history and floating chats. [What connected providers can receive](docs/guide.md#models-web-search-and-cloud-sharing)
- **Context you own.** Turns your corrections into plain Markdown files on your Mac and lets you share chosen sections with tools like ChatGPT Work mode, Claude Code, Claude Desktop, and Cursor.

## Try Beside

1. **Check your Mac.** You’ll need an Apple silicon Mac (M1 or newer) running macOS 14 or later.
2. **Open Beside.** Unzip the download, drag **Beside** into **Applications**, and open it. Because this build isn’t notarized by Apple yet, macOS may ask you to confirm it in **System Settings → Privacy & Security**. [Apple’s guide](https://support.apple.com/en-us/102445)
3. **Pick a model.** Beside recommends a local download for your Mac’s memory (8 GB, 16 GB or 32 GB+). You can also sign in with ChatGPT, use a provider API key, or connect a model you already run locally.
4. **Choose what Beside can see.** Turn on screen memory to remember work between visits, pick **Only when I ask** for a one-time look, or keep screen access off.
5. **Ask beside your work.** Point at what you’re looking at. Tap **⌥⇧Space** to type, hold it to speak, and press **Esc** to go back.

**What to expect.** On an M4 Pro running local Inkling 2 Mini, exact screen quotes land in ~50 ms and single-note lookups finish in ~4 seconds. Across 470 LongMemEval histories, Beside puts all supporting sessions in the top 5 on 86% of questions (beating keyword-only BM25) and on BEIR SciFact lands within 1.3 points of a dedicated neural retriever (`bge-small-en-v1.5`). [Performance and benchmarks](docs/performance.md)

## See it in use

<a href="https://pranavdulepet.github.io/beside/#nudge"><img src="website/media/nudge.png" width="560" alt="Beside surfaces the Lantern meeting note beside the Friday invite date in TextEdit."></a>

- While you edit a launch checklist, Beside surfaces the meeting note that says customer invites go out Monday. [Nudge](https://pranavdulepet.github.io/beside/#nudge)
- Check an essay’s claim against two research notes, then find and cite the ancient account online. [Writing](https://pranavdulepet.github.io/beside/#writing)
- At airline checkout, Beside checks your packing list and arrival weather before telling you to skip the £41.49 extra bag. [Flight](https://pranavdulepet.github.io/beside/#flight)
- Ask where to select pages 2 and 3 in Preview, then open them as a separate PDF. [Guidance](https://pranavdulepet.github.io/beside/#guidance)
- Let ChatGPT Work mode plan a trip using two sections of your notebook, then check what it read. [Connected agents](docs/walkthroughs.md#connected-agents)

[User guide](docs/guide.md) · [Walkthroughs](docs/walkthroughs.md) · [How it works](docs/architecture.md) · [Privacy & storage](docs/guide.md#where-your-data-lives) · [Security](SECURITY.md) · [Build from source](docs/development.md) · [Contribute](CONTRIBUTING.md) · [License](LICENSE) · [Credits](licenses/)
