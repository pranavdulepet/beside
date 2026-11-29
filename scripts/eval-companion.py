"""Exercise the floating sheet with unseen, disposable sources and an existing local GGUF."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile
import time
from uuid import uuid4

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--model", type=Path, required=True)
parser.add_argument("--binary", type=Path, default=Path("src-tauri/target/debug/beside"))
opts = parser.parse_args()
passage = "Collect the ceramic tokens for the kiln room from the willow cabinet, tray 8."
question = "Where do I pick up the kiln-room tokens for today's workshop?"
with tempfile.TemporaryDirectory(prefix="beside-scenarios-") as folder:
    root = Path(folder)
    p = subprocess.Popen([str(opts.binary.resolve()), "--fixture-rpc", "--notebook", folder],
                         stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)

    def rpc(op, stream=False, **args):
        start = time.monotonic()
        first = None
        p.stdin.write(json.dumps({"operation": op, "args": args, "stream": stream}) + "\n")
        p.stdin.flush()
        while True:
            row = json.loads(p.stdout.readline())
            if row.get("event"):
                if first is None and str(row.get("payload", {}).get("delta", "")).strip():
                    first = time.monotonic() - start
            elif "error" in row:
                raise RuntimeError(row["error"])
            else:
                return row["ok"], first, time.monotonic() - start

    def ask(label, query, required=(), titles=(), abstain=False, exclude_titles=()):
        reply, first, total = rpc("activityAsk", stream=True, text=query, turn=str(uuid4()), allowGeneral=True)
        answer = reply["answer"].casefold()
        sources = [s["title"] for s in reply["sources"]]
        passed = (all(word in answer for word in required) and all(title in sources for title in titles)
                  and all(title not in sources for title in exclude_titles))
        if abstain:
            plain = answer.replace("’", "'").replace("don't", "do not").replace("doesn't", "does not")
            passed &= any(s in plain for s in ["no evidence", "does not", "do not", "not mentioned", "not specified", "no mention", "not say", "no information", "cannot", "can't", "not indicate", "not identify", "unknown", "no one is named", "no source", "nothing in"])
        print(json.dumps({"case": label, "pass": passed, "answer": reply["answer"], "sources": sources,
                          "first_seconds": first, "complete_seconds": total}, ensure_ascii=False), flush=True)
        return passed

    try:
        rpc("fixtureInkling", path=str(opts.model.resolve(strict=True)))
        rpc("companionSetup", step="ready")
        (root / "apple-notes.json").write_text(json.dumps([["handover","Closing rota",passage],
                ["unrelated","Lighting plan","The workshop projector stays on until six."]]))
        rpc("refreshAppleNotes")
        checks = [ask("Notes only", question, ("willow", "8"), ("Closing rota",), exclude_titles=("Lighting plan",))]
        rpc("removeAppleNotes")
        (root / "example.mbox").write_text("From office@example.org Tue Nov 17 12:00:00 2026\n"
                "Subject: Closing instructions\nMessage-ID: <handover@example.org>\n\n" + passage + "\n")
        rpc("importMailExport")
        checks.append(ask("Mail only", question, ("willow", "8"), ("Closing instructions",)))
        rpc("removeMailInbox")
        rpc("activityConfigure", scope="displays")
        rpc("activityConfigure", enabled=True)
        rpc("fixtureActivity", source="display", title="Studio rota", body=passage)
        checks.append(ask("Screen only", question, ("willow","8"), ("Studio rota",)))
        rpc("refreshAppleNotes")
        checks.append(ask("Mixed sources", question, ("willow","8")))
        checks.append(ask("Missing evidence", "Who has the key to the willow cabinet? Say if the sources don't name anyone.", abstain=True))
        rpc("activityConfigure", enabled=False)
        (root / "apple-notes.json").write_text(json.dumps([
            ["east", "East desk handover", "Collect the ceramic tokens for the kiln room from tray 2."],
            ["west", "West desk handover", "Collect the ceramic tokens for the kiln room from tray 8."]]))
        rpc("refreshAppleNotes")
        checks.append(ask("Conflicting undated records", "Which tray holds the ceramic tokens for the kiln room?",
                          ("2", "8"), ("East desk handover", "West desk handover")))
        if not all(checks): raise SystemExit("Inspect failed answers above.")
    finally:
        p.stdin.close()
        p.wait(timeout=30)
