# Using Beside on your Mac

Beside lives in two places: a **floating sheet** (**⌥⇧Space**) for quick questions in any app, and a **notebook** for longer work, saved preferences, and settings.

## First launch

Download **Beside-macOS.zip**, unzip it, drag **Beside** into **Applications**, and open it. You’ll need an Apple silicon Mac running macOS 14 or later. Because this build isn’t notarized by Apple yet, macOS may ask you to confirm it under **System Settings → Privacy & Security → Open Anyway**. [Download Beside](https://github.com/pranavdulepet/beside/releases/latest/download/Beside-macOS.zip) · [Apple’s guide](https://support.apple.com/en-us/102445)

1. **Choose a model.** Beside suggests a local model based on your Mac’s memory, starting at 8 GB. You can also sign in with ChatGPT, enter a provider API key for Claude or Gemini, or use an existing local model.
2. **Choose screen access.** Pick **Turn on screen memory** to remember work across windows, **Only when I ask** for a one-time look when you press the shortcut, or **Keep it off**. A one-time look stays in memory for up to ten minutes. Your question, answer and quoted line can still appear in the chat. You can change or pause screen access in **Sources** or the menu bar.

## Updating Beside

Beside checks GitHub for new releases when it opens and every 12 hours while it runs. If a newer Mac release is ready, open the Beside menu-bar icon and choose **Beside [version] available…** to open the official ZIP download. Quit Beside, unzip the download, replace the app in the same Applications folder, and reopen it. Your existing notebook opens from its original folder. [Latest download](https://github.com/pranavdulepet/beside/releases/latest/download/Beside-macOS.zip)

If your copy has no update notice, you can use the same download link. macOS may ask you to approve the community build under **System Settings → Privacy & Security**. If you signed your own copy, use the local installer with the same identity to keep your permissions. [Local installation](development.md#package-and-distribute)

## Asking from any app

- **Type or speak:** Point at the line or window you’re asking about. Tap **⌥⇧Space** to type, or hold it to speak. Press **Esc** to dismiss.
- **Check selected text:** In apps that support macOS Services, select text and choose **Services → Ask Beside about selection**.
- **On-screen pointers:** Ask “Where do I click?” in an allowed window and Beside highlights the control on screen. Click **Next step →** for multi-step guidance.
- **Read aloud:** Click **Speak** under a reply to hear it with a Mac voice.
- **Quiet suggestions:** When screen memory and suggestions are on, a small dot appears in the menu bar during a pause in typing if Beside spots a matching note, error, reply draft, or upcoming meeting. Dismissing a suggestion hides repeats for seven days.

On a 48 GB M4 Pro, Inkling finished a cited answer from one saved note in 11.2 seconds in the 1.4.23 check. Longer conversation histories took 17.7 seconds at the median. [Local timings, answer quality and examples of misses](performance.md)

## Choosing what Beside remembers

Open **What Beside knows → Sources** to turn each source on or off:

- **Screen memory:** Pick specific apps, specific websites, or **All displays**. An optional setting includes other open windows in local answers. Beside cleans up screen text older than 30 days and previews older than 24 hours when it runs.
- **Notes and Mail:** Import Apple Notes or exported Apple Mail folders so Beside can search them even when those apps are closed. Removing an import also clears its quotes from saved chats.
- **Folders:** Pick folders on your Mac to search local text, Markdown, PDF, Word, and spreadsheet files.
- **Calendar and Meetings:** Turn on upcoming meeting briefs, or use **Record a meeting** (macOS 15+) for local transcripts and action items.

## Where your data lives

New notebooks live in `~/Beside`. Upgrades reopen your existing notebook in its original folder. Settings lets you open it in Finder, export a copy, or move it to the Trash. If both notebooks exist, you can switch between them there.

- **Encrypted database (`.beside/moments.db`):** Stores floating chats, saved screen passages, imports, and search indexes. Its key lives in your macOS Keychain.
- **Plain Markdown (`desk/` and `scroll/`):** Stores notebook chats, preferences, relationships, dated memories, and reusable skills so you can read or edit them in any text editor.
- **Optional files:** Daily screen journals (off by default) and meeting recordings are ordinary files inside `.beside/`. A notebook export is a readable ZIP at the location you choose.

When you remove a Notes or Mail import, Beside removes its passages and cleans up quotations, replies and follow-up rewrites that used them in saved floating chats. Forgetting a screen or letting it expire does the same for that screen. Beside keeps your own questions, unrelated turns and quotations still supported by another source. Retiring a preference ends its use as a current preference and preserves its dated history. Original notes and email, earlier exports, backups and copies you already shared remain under their owners’ control.

## Models, web search, and cloud sharing

**On-device** selects the model for the floating assistant. The notebook has its own model choice for conversations and readings you start. Saved cloud keys can stay connected. Automatic learning uses a model on your Mac and waits if one is unavailable. Public lookups and model downloads use the network separately.

- **Public search.** A current public question can send its search terms to Exa or a fallback (Brave if configured, then DuckDuckGo). Exa can also receive a public result URL to fetch the page. Private-looking queries are filtered. The search service sees the terms it receives.
- **Destination weather.** With forecasts enabled, a supported baggage question can send the arrival airport’s rounded coordinates to Open-Meteo. Beside picks the travel date locally. Your packing list stays on your Mac.
- **Cloud answers.** When you enable a provider for the floating assistant, it can receive the question you type, eligible profile memories and permitted screen content. An image-capable provider can receive a screen image when a visual question uses one. Imported Notes and Mail, Messages drafts, the open-window list and files from your folders are local-only sources. An allowed screen or a question you type can itself contain personal information.
- **Mask identifying text.** For cloud-assisted replies, this option keeps images local, substitutes temporary aliases for recognized names, email addresses, phone numbers and home paths, and redacts recognized secrets. A provider still receives the surrounding text, which can identify a person or project.
- **Other connections.** Tinfoil processes text remotely after Beside verifies its confidential router. In a notebook chat, you can explicitly share attached file excerpts and image previews for one reply. A configured image-generation provider can receive the prompt you approve. Downloading a recommended model contacts its publisher. Official builds can check the signed model list weekly while idle.

## Teaching preferences and sharing with other tools

Click **Correct** under any answer to teach Beside how you prefer things done. You can review, edit, or retire any preference in **Memory**.

In **Connections**, you can connect tools like **ChatGPT Work mode (Codex)**, **Claude Code**, **Claude Desktop**, and **Cursor** over a local connection on your Mac:

- Choose exactly which sections each tool can read (for example, sharing **How you decide** while leaving **People** unchecked).
- Every tool gets its own revocable token and shows up in **Recent activity** so you can inspect what it read. A connected tool can send what it reads to its own model or store a copy.
- **Answer for me** requires your permission, at least 20 reviewed predictions for that agent with the same question, choices and sharing scope, and a score meeting your confidence threshold. Other questions wait for you.

## Troubleshooting

- **Shortcut does nothing:** Open Beside from the menu bar; **Sources** will flag if another app already uses **⌥⇧Space**.
- **Beside can’t see a window:** Check **Sources** and verify Screen Recording / Accessibility are enabled in **System Settings → Privacy & Security**, then reopen Beside.
- **A note isn’t showing up:** Refresh Apple Notes in **Sources**, or add the folder containing your file.

### Opening an earlier notebook

Beside reopens an existing encrypted notebook with its original Keychain key. If both notebook folders exist, open Notebook → Settings and choose **Open earlier notebook** or **Open current notebook**. Switching restarts Beside. Each history keeps its own permissions, agent connections and model settings. If the key is missing, restore it from the original Mac’s Keychain.
