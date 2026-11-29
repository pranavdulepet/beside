"""Score the shipping retriever on BEIR SciFact, using only a disposable notebook."""
import argparse
import csv
import hashlib
import io
import json
import math
import re
import sqlite3
import statistics
import subprocess
import tempfile
import time
import zipfile
from collections import defaultdict
from pathlib import Path

DIGEST = "536e14446a0ba56ed1398ab1055f39fe852686ecad24a6306c80c490fa8e0165"


def score(queries, judgments, retrieve):
    hits, recalls, gains, reciprocal, latency = [], [], [], [], []
    for qid, relevant in judgments.items():
        start = time.perf_counter()
        ranked = retrieve(queries[qid])[:5]
        latency.append((time.perf_counter() - start) * 1000)
        grades = [relevant.get(doc, 0) for doc in ranked]
        ideal = sorted(relevant.values(), reverse=True)[:5]

        def dcg(values):
            return sum((2**g - 1) / math.log2(i + 2) for i, g in enumerate(values))

        hits.append(bool(grades and grades[0]))
        recalls.append(sum(g > 0 for g in grades) / len(relevant))
        reciprocal.append(next((1 / (i + 1) for i, g in enumerate(grades) if g), 0))
        gains.append(dcg(grades) / dcg(ideal))
    return {name: round(statistics.mean(values), 5) for name, values in
            [("hit@1", hits), ("recall@5", recalls), ("mrr@5", reciprocal), ("ndcg@5", gains)]} | {
                "median_ms": round(statistics.median(latency), 2),
                "p95_ms": round(sorted(latency)[math.ceil(.95 * len(latency)) - 1], 2)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--binary", type=Path, default=Path("src-tauri/target/debug/beside"))
    args = parser.parse_args()
    if hashlib.sha256(args.archive.read_bytes()).hexdigest() != DIGEST:
        parser.error("Expected the original BEIR SciFact archive. See docs/development.md.")
    with zipfile.ZipFile(args.archive) as archive:
        corpus = [json.loads(line) for line in archive.open("scifact/corpus.jsonl")]
        queries = {row["_id"]: row["text"] for row in map(json.loads, archive.open("scifact/queries.jsonl"))}
        judged = defaultdict(dict)
        for row in csv.DictReader(io.TextIOWrapper(archive.open("scifact/qrels/test.tsv")), delimiter="\t"):
            if int(row["score"]) > 0:
                judged[row["query-id"]][row["corpus-id"]] = int(row["score"])

    rows = [(d["_id"], d["title"], d["text"]) for d in corpus]
    ids = {"apple-note:" + hashlib.sha256(key.encode()).hexdigest(): key for key, _, _ in rows}
    with sqlite3.connect(":memory:") as db:
        db.execute("CREATE VIRTUAL TABLE docs USING fts5(id UNINDEXED,title,body,tokenize='porter unicode61')")
        db.executemany("INSERT INTO docs VALUES(?,?,?)", rows)

        def baseline(text):
            words = dict.fromkeys(re.findall(r"[^\W_]+", text.casefold()))
            query = " OR ".join(f'"{word}"' for word in words)
            return [r[0] for r in db.execute("SELECT id FROM docs WHERE docs MATCH ? ORDER BY bm25(docs),id LIMIT 5", (query,))]

        print("SQLite BM25", score(queries, judged, baseline), flush=True)
    with tempfile.TemporaryDirectory(prefix="beside-eval-") as folder:
        Path(folder, "apple-notes.json").write_text(json.dumps(rows))
        with subprocess.Popen([str(args.binary.resolve()), "--fixture-rpc", "--notebook", folder],
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as core:
            def rpc(operation, **payload):
                core.stdin.write(json.dumps({"operation": operation, "args": payload}) + "\n")
                core.stdin.flush()
                response = json.loads(core.stdout.readline())
                if "error" in response:
                    raise RuntimeError(response["error"])
                return response["ok"]

            def retrieve(text):
                return [ids[key] for key in rpc("fixtureRetrieval", query=text)]

            try:
                rpc("refreshAppleNotes")
                print("Beside before indexing", score(queries, judged, retrieve), flush=True)
                count = rpc("fixtureIndexPassages")
                if count != len(rows):
                    raise RuntimeError(f"Only {count}/{len(rows)} passages were indexed.")
                print("Beside after indexing", score(queries, judged, retrieve), flush=True)
            finally:
                core.stdin.close()


if __name__ == "__main__":
    main()
