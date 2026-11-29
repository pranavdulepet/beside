use super::*;
use crate::{app, models};
use std::time::Duration;

#[test]
#[ignore = "Uses a local model protocol fixture on loopback"]
fn forgetting_a_pointed_source_keeps_an_independent_reply_with_the_same_wording() {
    const DETAIL: &str = "I reserved three brass lanterns for the workshop.";
    for kind in ["note", "mail"] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("notebook");
        let key = [52; 32];
        let s = Store::with_key(root.clone(), &key).unwrap();
        app::setup(&s).unwrap();
        let source_id = if kind == "note" {
            let notes = json!([["lamps", "Workshop supplies", DETAIL]]);
            activity::imported::import_notes(
                &s,
                notes.to_string().as_bytes(),
                &s.get("activityEpoch").unwrap(),
            )
            .unwrap();
            format!("apple-note:{}", hash("lamps"))
        } else {
            let mbox = dir.path().join("workshop.mbox");
            std::fs::write(&mbox, format!("From studio@example.org Sat Nov 21 12:00:00 2026\nSubject: Workshop supplies\nMessage-ID: <lamps@example.org>\n\n{DETAIL}\n")).unwrap();
            activity::mail_archive::import(&s, &mbox).unwrap();
            format!("apple-mail:{}", hash("<lamps@example.org>"))
        };
        let epoch = s.get("activityEpoch").unwrap();
        s.set("activitySettings", &json!({"enabled":true,"scope":"selected","sources":["com.apple.TextEdit"],"generation":1})).unwrap();
        *LAST.lock().unwrap() = Some(Gesture {
            id: "exercise".into(),
            pending: false,
            time: Instant::now(),
            payload: json!({"epoch":epoch,"generation":1,"point":{"app":"TextEdit","source":"com.apple.TextEdit","line":"Worksheet"}}),
        });
        s.set("model", &json!({"runtime":"Ollama","name":"workshop"}))
            .unwrap();
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        models::OLLAMA_TEST_PORT.set(Some(server.server_addr().to_ip().unwrap().port()));
        let worker = std::thread::spawn(move || {
            for (index, reply) in ["Three.", "3", "Three."].iter().enumerate() {
                let mut req = server
                    .recv_timeout(Duration::from_secs(15))
                    .unwrap()
                    .unwrap();
                assert_eq!(req.url(), "/api/chat");
                let body: Value = serde_json::from_reader(req.as_reader()).unwrap();
                let messages = body["messages"].as_array().unwrap();
                let payload: Value =
                    serde_json::from_str(messages.last().unwrap()["content"].as_str().unwrap())
                        .unwrap();
                match index {
                    0 => assert!(payload["earlier_passages"][0]["text"]
                        .as_str()
                        .unwrap()
                        .contains(DETAIL)),
                    1 => assert!(messages
                        .iter()
                        .any(|m| m["role"] == "assistant" && m["content"] == "Three.")),
                    _ => {
                        assert!(payload.to_string().contains("triangle"));
                        assert!(!body.to_string().contains(DETAIL));
                        assert!(!messages
                            .iter()
                            .any(|m| m["role"] == "assistant" && m["content"] == "Three."));
                    }
                }
                req.respond(tiny_http::Response::from_string(
                    json!({"message":{"content":reply},"done":true}).to_string(),
                ))
                .unwrap();
            }
        });
        let chat = uuid::Uuid::new_v4().to_string();
        let mut turns: Vec<Value> = Vec::new();
        let questions = [
            "How many brass lanterns did I reserve for the workshop?",
            "Write that as a digit.",
            "New topic. How many sides does this shape have?",
        ];
        for (index, text) in questions.iter().enumerate() {
            let mut args = json!({"chatId":chat,"text":text,"epoch":epoch,"ignoreScreen":true});
            if index < 2 {
                args["gesture"] = json!("exercise");
            } else {
                args["selection"] = json!("A triangle has three sides.");
            }
            if let Some(previous) = turns.last() {
                args["previousTurn"] = previous["id"].clone();
                args["history"] = json!(turns);
            }
            let mut reply = app::action(&s, "activityAsk", &args).unwrap();
            assert_eq!(reply["answer"], ["Three.", "3", "Three."][index]);
            if index < 2 {
                assert_eq!(reply["sources"], json!([]));
                assert_eq!(reply["sourceInputs"], json!([source_id]));
            } else {
                assert_eq!(reply["historyTracked"], true);
                assert!(reply["sourceInputs"].is_null());
            }
            reply["question"] = json!(text);
            reply["id"] = json!(id());
            turns.push(reply);
            app::action(
                &s,
                "saveFloatingChat",
                &json!({"chats":[{"id":chat,"epoch":epoch,"turns":turns}]}),
            )
            .unwrap();
        }
        worker.join().unwrap();
        models::OLLAMA_TEST_PORT.set(None);
        expire(true);
        let remove = if kind == "note" {
            "removeAppleNotes"
        } else {
            "removeMailInbox"
        };
        app::action(&s, remove, &json!({})).unwrap();
        drop(s);
        let reopened = Store::with_key(root, &key).unwrap();
        app::setup(&reopened).unwrap();
        let saved = app::action(&reopened, "floatingChats", &json!({})).unwrap();
        let after = saved[0]["turns"].as_array().unwrap();
        assert_eq!(after.len(), 3);
        for (index, turn) in after.iter().enumerate() {
            assert_eq!(turn["question"], questions[index]);
            assert_eq!(
                turn["answer"],
                if index < 2 {
                    "Source passage removed."
                } else {
                    "Three."
                }
            );
        }
        assert!(!saved.to_string().contains(&source_id));
    }
}
