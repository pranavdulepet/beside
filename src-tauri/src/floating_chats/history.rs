use super::{task_context::RECENT, KIND};
use crate::{conversation::words, store::*};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::LazyLock;

fn source_ids(turn: &Value) -> BTreeSet<String> {
    ["sources", "sourceInputs"]
        .iter()
        .flat_map(|key| turn[*key].as_array().into_iter().flatten())
        .filter_map(|r| r.as_str().or_else(|| r["id"].as_str()))
        .map(str::to_owned)
        .collect()
}

fn provider(turn: &Value) -> Option<&str> {
    (turn["brain"]["mode"] == "cloud")
        .then(|| turn["brain"]["provider"].as_str())
        .flatten()
}

fn refers_back(question: &str) -> bool {
    static CUE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)\b(it|that|those|them|this|these|above|earlier|previous|again|instead|rephrase|reword|shorter|longer|elaborate|continue)\b|^\s*(?:and |what about |why[?!. ]*$|in (?:plain |simple )?(?:words|english|french|spanish)\b)"
    ).unwrap()
    });
    CUE.is_match(question)
}

fn new_subject(question: &str) -> bool {
    static CUE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)^\s*(?:new (?:topic|subject|question)|different (?:topic|subject|question)|unrelated(?: question)?|on another (?:topic|subject))\b"
    ).unwrap()
    });
    CUE.is_match(question)
}

fn add_inputs(turn: &mut Value, mut ids: BTreeSet<String>) {
    if ids.is_empty() {
        return;
    }
    ids.extend(source_ids(turn));
    for receipt in turn["sources"].as_array().into_iter().flatten() {
        if let Some(id) = receipt.as_str().or_else(|| receipt["id"].as_str()) {
            ids.remove(id);
        }
    }
    if !ids.is_empty() {
        turn["sourceInputs"] = json!(ids);
    }
}

#[derive(Default)]
pub(crate) struct HistoryInputs(Vec<(Option<String>, BTreeSet<String>)>);

impl HistoryInputs {
    pub(crate) fn record(self, reply: &mut Value) {
        if reply["historyTracked"] == true || !reply["brain"].is_object() {
            return;
        }
        reply["historyTracked"] = json!(true);
        let visible_to = provider(reply);
        let ids = self
            .0
            .into_iter()
            .filter(|(original, _)| visible_to.is_none() || original.as_deref() == visible_to)
            .flat_map(|(_, ids)| ids)
            .collect();
        add_inputs(reply, ids);
    }
}

// Look up the dependencies in the saved turn. Neither its IDs nor those of any
// unrelated source need to appear in a prompt or in the visible citations.
pub(crate) fn prepare(s: &Store, request: &mut Value) -> Res<HistoryInputs> {
    let mut admitted = HistoryInputs::default();
    let Some(history) = request["history"].as_array().filter(|h| !h.is_empty()) else {
        return Ok(admitted);
    };
    let (Some(chat), Some(previous)) =
        (request["chatId"].as_str(), request["previousTurn"].as_str())
    else {
        return Ok(admitted);
    };
    let saved = if request["transient"] == true {
        None
    } else {
        s.optional_doc(KIND, chat)?
    };
    if let Some(saved) = &saved {
        if saved["epoch"] != request["epoch"]
            || saved["turns"]
                .as_array()
                .and_then(|v| v.last())
                .is_none_or(|t| t["id"] != previous)
        {
            return Err("The conversation changed. Reopen it to continue.".into());
        }
    }
    let question = request["text"].as_str().unwrap_or("");
    let reset = new_subject(question);
    let followup = !reset && refers_back(question);
    let terms = words(question);
    let mut recent = Vec::new();
    let mut reuse_previous = true;
    for row in &history[history.len().saturating_sub(RECENT)..] {
        let turn = if let Some(saved) = &saved {
            saved["turns"]
                .as_array()
                .into_iter()
                .flatten()
                .rev()
                .find(|t| match row["id"].as_str() {
                    Some(id) => t["id"] == id,
                    None => t["question"] == row["question"] && t["answer"] == row["answer"],
                })
                .ok_or("The saved conversation changed. Reopen it to continue.")?
        } else {
            row
        };
        let ids = source_ids(turn);
        // Without a saved receipt for a source-backed transient answer, keep
        // that answer local even if the next question chooses a cloud model.
        let shared_with = if saved.is_some() {
            provider(turn)
        } else if ids.is_empty() {
            row["sharedWith"].as_str()
        } else {
            None
        };
        let mut message =
            json!({"question":turn["question"],"answer":turn["answer"],"sharedWith":shared_with});
        if ids.is_empty() {
            recent.push(message);
            continue;
        }
        let last = turn["id"] == previous;
        let subject = format!(
            "{} {}",
            turn["question"].as_str().unwrap_or(""),
            turn["answer"].as_str().unwrap_or("")
        );
        let relevant =
            !reset && ((last && followup) || terms.intersection(&words(&subject)).next().is_some());
        if relevant {
            admitted.0.push((shared_with.map(str::to_owned), ids));
        } else {
            message["answer"] = json!("Earlier reply omitted.");
            if last {
                reuse_previous = false;
            }
        }
        recent.push(message);
    }
    request["history"] = json!(recent);
    if !reuse_previous || reset {
        request["sources"] = json!([]);
    }
    Ok(admitted)
}

// Old builds saved some rewrites without the provenance of the earlier answer.
// Bind them before changing any turn, so a chain of rewrites can be reconciled.
pub(super) fn bind_legacy(turns: &mut [Value]) {
    for i in 1..turns.len() {
        let (past, current) = turns.split_at_mut(i);
        let previous = &past[i - 1];
        let current = &mut current[0];
        let question = current["question"].as_str().unwrap_or("");
        if current["historyTracked"] != true
            && current["brain"].is_object()
            && !new_subject(question)
            && refers_back(question)
            && provider(current).is_none_or(|p| provider(previous) == Some(p))
        {
            add_inputs(current, source_ids(previous));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rewording_inherits_only_history_its_model_can_read() {
        let folder = tempfile::tempdir().unwrap();
        let s = Store::with_key(folder.path().into(), &[8; 32]).unwrap();
        let earlier = json!({"id":"one","question":"Courier pickup time?","answer":"14:20","sourceInputs":["apple-note:a"],"brain":{"mode":"local"}});
        s.put(
            KIND,
            &json!({"id":"thread","epoch":"today","turns":[earlier]}),
        )
        .unwrap();
        let input = json!({"chatId":"thread","previousTurn":"one","epoch":"today","history":[{"id":"one","question":"Courier pickup time?","answer":"14:20","sharedWith":"ChatGPT"}]});
        let mut request = input.clone();
        request["text"] = json!("Spell that out in words, please.");
        let history = prepare(&s, &mut request).unwrap();
        assert!(request["history"][0]["sharedWith"].is_null());
        let mut local = json!({"brain":{"mode":"local"}});
        history.record(&mut local);
        assert_eq!(local["sourceInputs"], json!(["apple-note:a"]));
        let mut public = json!({"brain":{"mode":"local"},"historyTracked":true,"webSources":[{"title":"Public reference"}]});
        prepare(&s, &mut request).unwrap().record(&mut public);
        assert!(public["sourceInputs"].is_null());
        let mut cloud = json!({"brain":{"mode":"cloud","provider":"ChatGPT"}});
        prepare(&s, &mut request).unwrap().record(&mut cloud);
        assert!(cloud["sourceInputs"].is_null());
        let mut unrelated = input;
        unrelated["text"] = json!("How many sides does a regular hexagon have?");
        let mut result = json!({"brain":{"mode":"local"}});
        prepare(&s, &mut unrelated).unwrap().record(&mut result);
        assert!(!unrelated.to_string().contains("14:20") && result["sourceInputs"].is_null());
        assert_eq!(unrelated["history"][0]["question"], earlier["question"]);
    }

    #[test]
    fn an_old_chain_of_rewrites_stops_at_an_independent_reply() {
        let mut turns = vec![
            json!({"question":"What label goes on the crate?","answer":"A teal fern.","sources":[{"id":"apple-note:crate"}]}),
            json!({"question":"Phrase that differently","answer":"Mark it with a blue-green leaf.","brain":{"mode":"local"}}),
            json!({"question":"And in French?","answer":"Une feuille bleu-vert.","brain":{"mode":"local"}}),
            json!({"question":"What is nine plus seven?","answer":"16","brain":{"mode":"local"}}),
        ];
        bind_legacy(&mut turns);
        assert_eq!(turns[1]["sourceInputs"], json!(["apple-note:crate"]));
        assert_eq!(turns[2]["sourceInputs"], turns[1]["sourceInputs"]);
        assert!(turns[3]["sourceInputs"].is_null());
    }

    #[test]
    fn transient_replies_track_sources_without_exposing_receipt_ids_or_private_history_to_cloud() {
        let folder = tempfile::tempdir().unwrap();
        let s = Store::with_key(folder.path().into(), &[6; 32]).unwrap();
        let mut input = json!({"chatId":"window","transient":true,"previousTurn":"one","text":"Translate that.",
            "history":[{"id":"one","question":"Dispatch time?","answer":"14:20","sources":["apple-note:test"],"sharedWith":"ChatGPT"}]});
        let history = prepare(&s, &mut input).unwrap();
        assert_eq!(
            input["history"],
            json!([{"question":"Dispatch time?","answer":"14:20","sharedWith":null}])
        );
        let mut output = json!({"brain":{"mode":"local"}});
        history.record(&mut output);
        assert_eq!(output["sourceInputs"], json!(["apple-note:test"]));
    }
}
