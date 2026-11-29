//! Keep verbatim excerpts attached to their import, including in older floating chats.
use super::KIND;
use crate::store::*;
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

pub(crate) type Passages<'a> = HashMap<String, (&'a str, &'a str)>;
type Snapshot<'a> = (&'a str, &'a Passages<'a>);
const INLINE_REMOVED: &str = "[quote removed]";
const QUOTE_FIELDS: [&str; 2] = ["quote", "supportingLine"];
static INLINE_QUOTE: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r#"“([^”]+)”|"([^"\n]+)"|‘([^’]+)’"#).unwrap());

fn source_id(source: &Value) -> Option<&str> {
    source["id"].as_str().or_else(|| source.as_str())
}

fn import_kind(id: &str) -> Option<&str> {
    if id.starts_with("apple-note:") {
        Some("note")
    } else if id.starts_with("apple-mail:") {
        Some("mail")
    } else {
        None
    }
}

// Early menu and proactive replies kept the title and exact passage but no ID.
// Bind only when both match. If two imports independently support it, retain both.
fn bind_legacy(db: &Connection, turn: &mut Value) -> Res<()> {
    if turn["sources"].as_array().is_some_and(|v| !v.is_empty())
        || turn["files"].as_array().is_some_and(|v| !v.is_empty())
    {
        return Ok(());
    }
    let (Some(title), Some(quote)) = (turn["quoteTitle"].as_str(), turn["quote"].as_str()) else {
        return Ok(());
    };
    if title.is_empty() || quote.trim().is_empty() {
        return Ok(());
    }
    let mut q = db.prepare_cached("SELECT DISTINCT id,kind FROM imported_passages WHERE title=? COLLATE NOCASE AND instr(body,?)>0 ORDER BY id").msg()?;
    let matches = q.query_map(params![title,quote], |r| {
        let kind: String = r.get(1)?;
        Ok(json!({"id":r.get::<_,String>(0)?,"title":title,"label":if kind=="mail" {"Mail"} else {"Notes"},"quote":quote}))
    }).msg()?.collect::<Result<Vec<_>,_>>().msg()?;
    if !matches.is_empty() {
        turn["sources"] = json!(matches);
    }
    Ok(())
}

fn clean_turn(
    db: &Connection,
    turn: &mut Value,
    snapshot: Option<Snapshot<'_>>,
) -> Res<(HashSet<String>, bool)> {
    let mut lost = HashSet::new();
    let mut import_changed = false;
    let Some(sources) = turn["sources"].as_array() else {
        return Ok((lost, false));
    };
    if !sources
        .iter()
        .filter_map(source_id)
        .filter_map(import_kind)
        .any(|kind| snapshot.is_none_or(|(target, _)| target == kind))
    {
        return Ok((lost, false));
    }
    let mut keep = Vec::new();
    let mut protected = HashSet::new();
    let answer = turn["answer"].as_str().unwrap_or("").trim();
    let quoted: Vec<_> = INLINE_QUOTE
        .captures_iter(answer)
        .filter_map(|c| c.iter().skip(1).flatten().next().map(|m| m.as_str()))
        .chain(
            answer
                .lines()
                .filter_map(|s| s.trim_start().strip_prefix('>').map(str::trim)),
        )
        .filter(|s| !s.is_empty())
        .collect();
    for source in sources {
        let id = source_id(source).unwrap_or("");
        let Some(kind) =
            import_kind(id).filter(|k| snapshot.is_none_or(|(target, _)| target == *k))
        else {
            if let Some(q) = source["quote"].as_str() {
                protected.insert(q.to_owned());
            }
            keep.push(source.clone());
            continue;
        };
        let old: Option<String> = db
            .prepare_cached("SELECT body FROM imported_passages WHERE id=? AND kind=? LIMIT 1")
            .msg()?
            .query_row(params![id, kind], |r| r.get(0))
            .optional()
            .msg()?;
        let current = match snapshot {
            Some((_, next)) => next.get(id).map(|(_, body)| *body),
            None => old.as_deref(),
        };
        import_changed |= current.is_none() || current != old.as_deref();
        let mut quotes = Vec::new();
        if let Some(q) = source["quote"].as_str() {
            quotes.push(q);
        }
        for field in QUOTE_FIELDS {
            if let Some(q) = turn[field].as_str() {
                if (sources.len() == 1 && (source["quote"].as_str().is_none() || old.is_none()))
                    || quotes.contains(&q)
                    || (field == "quote"
                        && source["title"].is_string()
                        && source["title"] == turn["quoteTitle"])
                    || old.as_ref().is_some_and(|body| body.contains(q))
                {
                    quotes.push(q);
                }
            }
        }
        // A saved answer may print the quoted line directly without a citation field.
        if let Some(body) = old.as_deref().filter(|old| Some(*old) != current) {
            quotes.extend(body.lines().map(str::trim).filter(|line| {
                !line.is_empty()
                    && (answer.lines().any(|s| s.trim() == *line)
                        || (line.split_whitespace().count() >= 3 && answer.contains(line)))
            }));
        }
        for &fragment in &quoted {
            if old.as_ref().is_some_and(|b| b.contains(fragment))
                || quotes.iter().any(|q| q.contains(fragment))
            {
                quotes.push(fragment);
            }
        }
        let mut citation_stale = false;
        for q in quotes.into_iter().filter(|q| !q.trim().is_empty()) {
            if current.is_some_and(|body| {
                if Some(body) == old.as_deref() {
                    body.contains(q)
                } else {
                    literal_spans(body, q).next().is_some()
                }
            }) {
                protected.insert(q.to_owned());
            } else {
                lost.insert(q.to_owned());
                if !answer.is_empty() && literal_spans(q, answer).next().is_some() {
                    lost.insert(answer.to_owned());
                }
                citation_stale |= source["quote"].as_str() == Some(q);
            }
        }
        if current.is_some() && !citation_stale {
            keep.push(source.clone());
        }
    }
    lost.retain(|q| {
        !protected
            .iter()
            .any(|kept| literal_spans(kept, q).next().is_some())
    });
    let lost_source = keep.len() != sources.len();
    if lost_source {
        turn["sources"] = Value::Array(keep);
        if let Some(obj) = turn.as_object_mut() {
            obj.remove("mealTask");
            if obj["sources"].as_array().is_some_and(Vec::is_empty)
                || matches!(
                    obj.get("workKind").and_then(Value::as_str),
                    Some("meal-plan" | "shopping" | "meal-choice")
                )
            {
                obj.remove("workKind");
            }
        }
    }
    if let Some(obj) = turn.as_object_mut() {
        for key in QUOTE_FIELDS {
            if obj
                .get(key)
                .and_then(Value::as_str)
                .is_some_and(|q| lost.contains(q))
            {
                obj.remove(key);
                if key == "quote" {
                    obj.remove("quoteTitle");
                }
            }
        }
    }
    Ok((lost, import_changed))
}

fn literal_spans<'a>(text: &'a str, quote: &'a str) -> impl Iterator<Item = (usize, usize)> + 'a {
    text.match_indices(quote)
        .filter_map(move |(start, matched)| {
            let end = start + matched.len();
            let inside_word = (matched.starts_with(char::is_alphanumeric)
                && text[..start].ends_with(char::is_alphanumeric))
                || (matched.ends_with(char::is_alphanumeric)
                    && text[end..].starts_with(char::is_alphanumeric));
            (!inside_word).then_some((start, end))
        })
}

fn redact_answer(turn: &mut Value, quotes: &HashSet<String>) {
    let Some(original) = turn["answer"].as_str() else {
        return;
    };
    let supported: Vec<_> = QUOTE_FIELDS
        .iter()
        .filter_map(|key| turn[*key].as_str())
        .chain(
            ["sources", "webSources"]
                .iter()
                .flat_map(|key| turn[*key].as_array().into_iter().flatten())
                .filter_map(|s| s["quote"].as_str()),
        )
        .collect();
    let mut spans = Vec::new();
    for q in quotes {
        if supported
            .iter()
            .any(|line| literal_spans(line, q).next().is_some())
        {
            continue;
        }
        spans.extend(literal_spans(original, q));
    }
    if spans.is_empty() {
        return;
    }
    spans.sort_unstable();
    let mut answer = String::new();
    let mut end = 0;
    for (a, b) in spans {
        if a >= end {
            answer.push_str(&original[end..a]);
            answer.push_str(INLINE_REMOVED);
        }
        end = end.max(b);
    }
    answer.push_str(&original[end..]);
    if answer.trim().trim_matches(['“', '”', '"', '‘', '’']) == INLINE_REMOVED {
        answer = "Quoted passage removed.".into();
    }
    turn["answer"] = json!(answer);
}

// A generated paraphrase cannot be split reliably. Preserve only the parts of
// its answer that can still be read in a surviving source, in their original order.
fn keep_supported_answer(
    db: &Connection,
    turn: &mut Value,
    snapshot: Option<Snapshot<'_>>,
    removed: &HashMap<String, String>,
) -> Res<()> {
    let answer = turn["answer"].as_str().unwrap_or("").trim();
    let mut spans = Vec::new();
    let mut surviving = Vec::new();
    for row in turn["sources"].as_array().into_iter().flatten() {
        let Some(id) = source_id(row).filter(|id| !removed.contains_key(*id)) else {
            continue;
        };
        let body: Option<String> = match snapshot {
            Some((kind, next)) if import_kind(id) == Some(kind) => {
                next.get(id).map(|(_, body)| (*body).to_owned())
            }
            _ => db
                .query_row(
                    "SELECT body FROM retrieval_passages WHERE id=?",
                    [id],
                    |r| r.get(0),
                )
                .optional()
                .msg()?,
        };
        let Some(body) = body else {
            continue;
        };
        let mut matches = Vec::new();
        if !answer.is_empty() && literal_spans(&body, answer).next().is_some() {
            matches.push((0, answer.len()));
        } else {
            let quote = row["quote"]
                .as_str()
                .filter(|q| !q.trim().is_empty() && literal_spans(&body, q).next().is_some());
            for line in quote.into_iter().chain(
                body.lines()
                    .map(str::trim)
                    .filter(|l| l.split_whitespace().count() >= 3),
            ) {
                matches.extend(literal_spans(answer, line));
            }
        }
        if let Some(&(a, b)) = matches.first() {
            let mut source = if row.is_object() {
                row.clone()
            } else {
                json!({"id":id})
            };
            source["quote"] = json!(&answer[a..b]);
            surviving.push(source);
            spans.extend(matches);
        }
    }
    spans.sort_unstable();
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for (start, end) in spans {
        if let Some(last) = ranges.last_mut().filter(|last| last.1 >= start) {
            last.1 = last.1.max(end);
        } else {
            ranges.push((start, end));
        }
    }
    let kept = ranges
        .iter()
        .map(|&(a, b)| &answer[a..b])
        .collect::<Vec<_>>()
        .join("\n");
    let mut result = json!({"question":turn["question"],"answer": if kept.is_empty() { "Source passage removed." } else {&kept},"sources":surviving});
    for field in ["id", "epoch", "at", "createdAt"] {
        if let Some(value) = turn.get(field) {
            result[field] = value.clone();
        }
    }
    *turn = result;
    Ok(())
}

pub(super) fn reconcile(
    db: &Connection,
    chat: &mut Value,
    snapshot: Option<Snapshot<'_>>,
) -> Res<()> {
    reconcile_sources(db, chat, snapshot, &HashMap::new())
}

fn reconcile_sources(
    db: &Connection, chat: &mut Value, snapshot: Option<Snapshot<'_>>,
    removed: &HashMap<String, String>,
) -> Res<()> {
    let Some(turns) = chat["turns"].as_array_mut() else {
        return Ok(());
    };
    for turn in turns.iter_mut() { bind_legacy(db, turn)?; }
    super::history::bind_legacy(turns);
    let mut earlier: HashSet<String> = HashSet::new();
    let no_prior_quotes = HashSet::new();
    for turn in turns {
        // Tracked turns record the earlier inputs their model actually received.
        // Only legacy turns need to infer a dependency from repeated wording.
        let prior_quotes = if turn["historyTracked"] == true { &no_prior_quotes } else { &earlier };
        // Uncited model inputs use the same deletion policy as visible receipts.
        // They only carry IDs and must never become visible citations.
        let inputs = turn.as_object_mut().and_then(|t| t.remove("sourceInputs"));
        if let Some(ids) = inputs.as_ref().and_then(Value::as_array).filter(|ids| !ids.is_empty()) {
            if !turn["sources"].is_array() { turn["sources"] = json!([]); }
            if let Some(rows) = turn["sources"].as_array_mut() {
                rows.extend(ids.iter().filter_map(Value::as_str).map(|id| json!({"id":id,"inputOnly":true})));
            }
        }
        let generated = turn["brain"].is_object() || inputs.as_ref().and_then(Value::as_array).is_some_and(|ids| !ids.is_empty());
        let (mut lost, import_changed) = clean_turn(db, turn, snapshot)?;
        let missing: Vec<_> = turn["sources"].as_array().into_iter().flatten()
            .filter_map(source_id).filter(|id| removed.contains_key(*id)).map(str::to_owned).collect();
        let rebuilt = !missing.is_empty() || (generated && import_changed);
        if rebuilt {
            // A model can paraphrase evidence. Retire its dependent answer and
            // pointers as well as the quote, while keeping the person's own question.
            for id in &missing {
                lost.extend(removed[id].lines().map(str::trim).filter(|line| !line.is_empty()).map(str::to_owned));
            }
            for field in ["answer", "quote", "supportingLine", "pointLine"] {
                if let Some(text) = turn[field].as_str().filter(|t| !t.is_empty()) { lost.insert(text.to_owned()); }
            }
            keep_supported_answer(db, turn, snapshot, removed)?;
        }
        // Follow-ups can repeat a quotation without citing the source again.
        // Leave independently sourced quotes and the user's own words intact.
        let independent = ["sources", "files", "webSources"]
            .iter()
            .any(|k| turn[*k].as_array().is_some_and(|v| !v.is_empty()))
            || turn["pointApp"].is_string();
        let next = lost.clone();
        if !independent {
            if let Some(obj) = turn.as_object_mut() {
                for field in QUOTE_FIELDS {
                    if let Some(q) = obj
                        .get(field)
                        .and_then(Value::as_str)
                        .filter(|q| !q.is_empty() && prior_quotes.iter().any(|line| line.contains(*q)))
                    {
                        lost.insert(q.to_owned());
                        obj.remove(field);
                        if field == "quote" {
                            obj.remove("quoteTitle");
                        }
                    }
                }
            }
        }
        let answer = turn["answer"].as_str().unwrap_or("").trim();
        // Short wording like a gate number can be a full quoted reply.
        // Only carry it forward when the answer marks it as a quotation or repeats it alone.
        if !independent && !prior_quotes.is_empty() {
            for fragment in INLINE_QUOTE
                .captures_iter(answer)
                .filter_map(|c| c.iter().skip(1).flatten().next().map(|m| m.as_str()))
            {
                if prior_quotes.contains(fragment)
                    || (fragment.split_whitespace().count() >= 3
                        && prior_quotes
                            .iter()
                            .any(|line| literal_spans(line, fragment).next().is_some()))
                {
                    lost.insert(fragment.to_owned());
                }
            }
        }
        lost.extend(
            prior_quotes
                .iter()
                .filter(|q| {
                    q.split_whitespace().count() >= 3 || (!independent && q.as_str() == answer)
                })
                .cloned(),
        );
        if !rebuilt && !lost.is_empty() {
            redact_answer(turn, &lost);
        }
        earlier.extend(next);
        if let Some(rows) = turn.get_mut("sources").and_then(Value::as_array_mut) {
            let inputs: Vec<_> = rows.iter().filter(|r| r["inputOnly"] == true).filter_map(source_id).map(str::to_owned).collect();
            rows.retain(|r| r["inputOnly"] != true);
            if !inputs.is_empty() { turn["sourceInputs"] = json!(inputs); }
        }
    }
    Ok(())
}

fn update_chats(
    tx: &Transaction<'_>,
    snapshot: Option<Snapshot<'_>>,
    epochs: Option<(&Value, &Value)>,
    removed: &HashMap<String, String>,
) -> Res<()> {
    // Other current chats also need the new epoch to keep their follow-ups usable.
    let ids = tx.prepare("SELECT id FROM docs WHERE kind=?1 AND (?2 OR instr(v,'apple-note:') OR instr(v,'apple-mail:') OR instr(v,'\"quoteTitle\"'))")
        .msg()?.query_map(params![KIND, epochs.is_some()], |r| r.get::<_,String>(0)).msg()?.collect::<Result<Vec<_>,_>>().msg()?;
    for id in ids {
        let raw: String = tx
            .query_row(
                "SELECT v FROM docs WHERE kind=? AND id=?",
                params![KIND, id],
                |r| r.get(0),
            )
            .msg()?;
        let mut chat: Value = serde_json::from_str(&raw).msg()?;
        reconcile_sources(tx, &mut chat, snapshot, removed)?;
        if chat.to_string() != raw {
            tx.execute("DELETE FROM floating_context WHERE chat=?", [&id]).msg()?;
        }
        if let Some((old, next)) = epochs.filter(|(old, _)| &chat["epoch"] == *old) {
            chat["epoch"] = next.clone();
            for turn in chat["turns"].as_array_mut().into_iter().flatten() {
                if turn.get("epoch") == Some(old) {
                    turn["epoch"] = next.clone();
                }
            }
        }
        let updated = chat.to_string();
        if updated != raw {
            tx.execute(
                "UPDATE docs SET v=? WHERE kind=? AND id=?",
                params![updated, KIND, id],
            )
            .msg()?;
        }
    }
    Ok(())
}

pub(crate) fn replace_snapshot(
    tx: &Transaction<'_>,
    kind: &str,
    next: &Passages<'_>,
    old_epoch: &Value,
    new_epoch: &Value,
) -> Res<()> {
    update_chats(tx, Some((kind, next)), Some((old_epoch, new_epoch)), &HashMap::new())
}

pub(crate) fn upgrade(s: &Store) -> Res<()> {
    let mut db = s.db.lock().unwrap();
    let tx = db.transaction().msg()?;
    if tx
        .execute(
            "INSERT OR IGNORE INTO kv VALUES ('importQuoteProvenance', '1')",
            [],
        )
        .msg()?
        != 0
    {
        update_chats(&tx, None, None, &HashMap::new())?;
    }
    tx.commit().msg()
}

pub(crate) fn screens_changed(tx: &Transaction<'_>, removed: &HashMap<String,String>) -> Res<()> {
    let old = Store::get_from(tx, "activityEpoch")?;
    let new = json!(id());
    update_chats(tx, None, Some((&old, &new)), removed)?;
    tx.execute("INSERT OR REPLACE INTO kv VALUES ('activityEpoch',?1),('lastImportEpoch',?1),('previousImportEpoch',?2)",
        params![new.to_string(),old.to_string()]).msg()?;
    Ok(())
}

pub(super) fn reconcile_transient(db: &Connection, chat: &mut Value) -> Res<()> {
    let mut missing = HashMap::new();
    for source in chat["turns"].as_array().into_iter().flatten()
        .flat_map(|t| ["sources","sourceInputs"].iter().flat_map(move |key|t[key].as_array().into_iter().flatten())).filter_map(source_id) {
        if ident(source).is_ok() && !db.query_row(
            "SELECT EXISTS(SELECT 1 FROM activity WHERE id=?)", [source], |r|r.get::<_,bool>(0)).msg()? {
            missing.insert(source.to_owned(),String::new());
        }
    }
    reconcile_sources(db, chat, None, &missing)
}
