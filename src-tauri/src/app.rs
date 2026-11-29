use crate::{engine, models, scroll, seal, sources, store::*};
use serde_json::{json, Value};
use std::path::Path;
pub fn setup(s: &Store) -> Res<()> {
    crate::activity::init(s)?;
    crate::forget::recover(s)?;
    crate::conversation::recover(s)?;
    crate::agent_link::resume(s)?;
    let ours = !s.root.join(".git").exists();
    scroll::init(s)?;
    if let Err(e) = crate::mirror::recover(s) {
        s.set("backgroundIssue", &json!(e))?;
    }
    if ours {
        atomic(
            &s.private().join("owned-history"),
            b"Beside private Scroll history\n",
        )?
    }
    if s.get("onboarded")? == true && s.get("onboardedAt")?.is_null() {
        s.set("onboardedAt", &json!(now()))?;
    }
    if s.get("current")?.is_null() {
        s.new_sheet()?;
    }
    Ok(())
}
fn text<'a>(a: &'a Value, k: &str) -> Res<&'a str> {
    a[k].as_str().ok_or_else(|| format!("Missing {k}."))
}
fn desk_day(a: &Value) -> Res<chrono::NaiveDate> {
    match a["day"].as_str() {
        Some(day) => chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").msg(),
        None => Ok(chrono::Local::now().date_naive()),
    }
}
fn visible_seal(s: &Store, k: &str) -> Res<Option<Value>> {
    Ok(s.list("sealed")?
        .into_iter()
        .find(|v| v["sheet"] == k)
        .map(|mut v| {
            if v["actual"].is_null() {
                v.as_object_mut().unwrap().remove("guess");
            }
            v
        }))
}

pub fn state(s: &Store) -> Res<Value> {
    let current = s.get("current")?;
    let k = current.as_str().ok_or("Missing current sheet.")?;
    let mut agents = s.list("agent")?;
    for a in &mut agents {
        a.as_object_mut().unwrap().remove("tokenHash");
        a["serverName"] = json!(a["link"]["slot"].as_str().unwrap_or("beside"));
        a.as_object_mut().unwrap().remove("link");
    }
    let versions = s
        .list("version")?
        .into_iter()
        .map(|v| json!({"id":v["id"],"date":v["date"],"reason":v["reason"]}))
        .collect::<Vec<_>>();
    let titles = crate::conversation::titles(s)?;
    let sheets = s
        .list("sheet")?
        .into_iter()
        .map(|mut v| {
            let t = s.sheet(v["id"].as_str().unwrap_or("")).unwrap_or_default();
            let first = titles
                .get(v["id"].as_str().unwrap_or(""))
                .map(String::as_str);
            v["title"] = json!(first
                .or_else(|| t.lines().find(|l| !l.trim().is_empty()))
                .unwrap_or("Blank sheet")
                .chars()
                .take(60)
                .collect::<String>());
            v
        })
        .collect::<Vec<_>>();
    let sealed = visible_seal(s, k)?;
    let mut correction = s.get("firstCorrection")?;
    if let Some(sheet) = correction["sheet"].as_str() {
        let guess = visible_seal(s, sheet)?;
        let question = s.sheet(sheet)?;
        correction["sealed"] = json!(guess);
        correction["question"] = json!(question);
    }
    let mut chat = s.optional_doc("chat", k)?;
    if let Some(turns) = chat.as_mut().and_then(|c| c["turns"].as_array_mut()) {
        for turn in turns {
            if let Some(files) = turn["files"].as_array_mut() {
                for file in files {
                    if let Some(obj) = file.as_object_mut() {
                        obj.remove("text");
                    }
                }
            }
        }
    }
    let scores = s.list("prediction")?;
    let entries = scroll::approved(s)?;
    let mut surprises = crate::mirror::reviews(&scores, &entries, chrono::Utc::now());
    surprises.truncate(3);
    let mut out = json!({"activityConfigured":s.get("activitySettings")?["scope"]=="displays" || s.get("activitySettings")?["sources"].as_array().is_some_and(|v|!v.is_empty()),"importOffer":s.get("importOffer")?,"notes":crate::memory::timeline(s)?,"autoListings":s.get("autoListings")?,"chat":chat,"skills":crate::conversation::skills(s)?,"firstCorrection":correction,"setup":s.get("onboarded")?,"mark":s.get("mark")?,"model":s.get("model")?,"sources":s.list("source")?,"requestedExport":s.get("requestedExport")?,"current":k,"sheet":s.sheet(k)?,"sheets":sheets,"sealed":sealed,"entries":scroll::hydrate(s,entries)?,"proposals":s.list("proposal")?,"versions":versions,"scores":scores,"surprises":surprises,"reading":s.get("reading")?, "firstReading":s.get("firstReading")?,"agents":agents,"detectedAgents":seal::detected(),"log":s.list("log")?,"busy":s.reading.load(std::sync::atomic::Ordering::SeqCst),"tuning":s.list("tune")?,"backgroundIssue":s.get("backgroundIssue")?,"globalShortcutReady":s.get("globalShortcutReady")?,"catalogConfigured":crate::catalog::configured(),"catalogOff":s.get("catalogOff")?,"catalogUpdated":s.get("catalogUpdated")?,"marginOff":s.get("marginOff")?,"marginMuted":s.get("marginMuted")?,"autoStamp":s.get("autoStamp")?,"planUsage":s.get(&format!("budget/{}/ChatGPT",chrono::Utc::now().format("%Y-%m")))?, "providers":s.list("provider")?,"routes":s.list("route")?,"sealUrl":s.get("sealUrl")?,"root":s.root.to_string_lossy()});
    out["otherNotebooks"]=json!(crate::notebook_location::alternatives(&sources::home(),&s.location));
    out["brain"] = crate::brain::status(s)?;
    out["proactive"] = json!({
        "settings": crate::proactive::settings(s)?,
        "nudge": crate::proactive::visible(s)
    });
    Ok(out)
}
fn finish_setup(s: &Store, companion: bool) -> Res<Value> {
    let _lock = s.edit.lock().unwrap();
    let lesson = s.get("firstCorrection")?;
    if companion && (s.get("onboarded")? == true || !lesson.is_null() || !s.get("firstReading")?.is_null()) {
        return Ok(Value::Null);
    }
    if s.get("mark")?.is_null() {
        if !companion {
            return Err("Your seal needs a brushstroke.".into());
        }
        let house_mark = serde_json::from_str(include_str!("../../src/signature.json")).msg()?;
        s.set("mark", &house_mark)?;
    }
    if s.get("onboardedAt")?.is_null() {
        s.set("onboardedAt", &json!(now()))?;
    }
    if lesson["kept"] == true
        && lesson["sheet"] == s.get("current")?
        && s.list("sealed")?
            .iter()
            .any(|v| v["sheet"] == lesson["sheet"] && !v["actual"].is_null())
    {
        s.new_sheet()?;
    }
    s.set("onboarded", &json!(true))?;
    s.set("firstCorrection", &Value::Null)?;
    Ok(Value::Null)
}

pub fn action(s: &Store, op: &str, a: &Value) -> Res<Value> {
    match op {
        "brainStatus" => crate::brain::status(s),
        "brainVerifyConfidential" => crate::brain::verify_confidential(),
        "brainConfigure" => crate::brain::configure(s, a),
        "overlayHighlight" => crate::overlay::replay(s,a),
        "speakReply" => crate::point::speak(text(a,"text")?),
        "stopSpeaking" => {crate::point::stop_speaking(); Ok(Value::Null)},
        "speechStatus" => Ok(json!(crate::point::speaking())),
        "overlayClear" => {
            crate::overlay::clear();
            Ok(Value::Null)
        }
        "overlayElements" => Ok(crate::overlay::describe_front(s)),
        "proactiveStatus" => Ok(json!({
            "settings": crate::proactive::settings(s)?,
            "nudge": crate::proactive::visible(s)
        })),
        "proactiveMeetingBrief" => crate::proactive::meeting_brief(s,a),
        "proactiveConfigure" => crate::proactive::configure(s, a),
        "proactiveReadMemory" => crate::proactive::read_profile(s, a),
        "proactiveDismiss" => crate::proactive::respond(s, a, true),
        "proactiveAccept" => crate::proactive::respond(s, a, false),
        "proactiveScan" => crate::proactive::scan_latest(s),
        "activityLogin" => crate::activity::login(
            a["enabled"]
                .as_bool()
                .ok_or("Choose whether to open Beside at login.")?,
        ),
        "activityAddFolder" => crate::activity_documents::configure(s, None),
        "activityRemoveFolder" => crate::activity_documents::configure(s, Some(text(a, "path")?)),
        "activityApps" => crate::activity::apps(),
        "personalMark" => s.get("mark"),
        "activitySettings" => crate::activity::settings(s),
        "discardOnDemandPoint" => { crate::point::dismiss(); Ok(Value::Null) }
        "companionSetup" => {
            let step = text(a, "step")?;
            match step {
                "screen" | "point" => {}
                "ready" => { finish_setup(s, true)?; }
                _ => return Err("Unknown setup step.".into()),
            }
            s.set("companionSetup", &json!(step))?;
            Ok(Value::Null)
        }
        "activityConfigure" => crate::activity::configure(s, a),
        "activityPermission" => crate::activity::permission(text(a, "kind")?),
        "activityRecallPreview" => crate::activity::recall_preview(s, a),
        "refreshAppleNotes" => crate::activity::imported::refresh_notes(s),
        "removeAppleNotes" => crate::activity::imported::remove(s,"note"),
        "removeMailInbox" => crate::activity::imported::remove(s,"mail"),
        "activityJournal" => crate::activity::journal(s),
        "typedQuestion" => crate::providers::typed_question(s, a),
        "meetingStart" => crate::meetings::control(s, "start", a["microphone"] == true),
        "meetingStop" => crate::meetings::control(s, "stop", false),
        "meetingStatus" => crate::meetings::control(s, "status", false),
        "meetingReveal" => crate::meetings::reveal(s),
        "meetingNotes" => crate::meetings::notes(s),
        "activityVision" => crate::weights::vision(s),
        "installEmbedding" => crate::weights::install_embedding(s),
        "activityAsk" => crate::activity::ask(s, a),
        "activitySource" if a["id"].as_str().is_some_and(|v| v.starts_with("apple-note:") || v.starts_with("apple-mail:")) => crate::activity::imported::source(s,text(a,"id")?),
        "activitySource" => crate::activity::source(s, text(a, "id")?),
        "activityCorrect" => crate::activity::correct(s, a),
        "activityForget" => crate::activity::forget(s, a),
        "floatingChats" => crate::floating_chats::list(s),
        "floatingChatSnapshot" => crate::floating_chats::snapshot(s,a),
        "saveFloatingChat" => crate::floating_chats::save(s,a,false),
        "importFloatingChats" => crate::floating_chats::save(s,a,true),
        "deleteFloatingChat" => crate::floating_chats::delete(s,a),
        "correctFloatingReply" => crate::floating_chats::correct(s,a),
        "activityEpoch" => s.get("activityEpoch"),
        "activityAnchor" => {
            let key = s.get("activityAnchor")?;
            let v = key
                .as_str()
                .and_then(|k| crate::activity::source(s, k).ok());
            Ok(
                v.map(|v| json!({"id":v["id"],"title":v["title"],"label":v["label"]}))
                    .unwrap_or_default(),
            )
        }
        "activityIntent" => {
            let result = s.get("activityControls")?;
            s.set("activityControls", &Value::Null)?;
            Ok(result)
        }
        "state" => state(s),
        "notebookMeasures" => crate::notebook_data::measures(s, desk_day(a)?),
        "exportNotebook" => {
            if let Some(path) = rfd::FileDialog::new()
                .set_file_name("Beside notebook.zip")
                .save_file()
            {
                crate::notebook_data::export(s, &path)?;
                Ok(json!(path))
            } else {
                Ok(Value::Null)
            }
        }
        "readingProgress" => s.get("readingProgress"),
        "firstReadingProgress" => crate::first_reading::progress(s),
        "nextChoice" => crate::seed::next(s),
        "seedAnswer" => crate::seed::answer(s, a),
        "discover" => Ok(json!(sources::discover())),
        "fit" => Ok(crate::local::fit(s)),
        "pull" => crate::jobs::pull(s, text(a, "name")?),
        "provider" => {
            crate::providers::configure(s, a)?;
            Ok(Value::Null)
        }
        "forgetProvider" => {
            crate::providers::disconnect(s, text(a, "provider")?)?;
            Ok(Value::Null)
        }
        "oauth" => crate::providers::oauth(
            s,
            text(a, "provider")?,
            crate::providers::PlanAccess::Credential,
        ),
        "connectPlan" => {
            crate::providers::oauth(s, "ChatGPT", crate::providers::PlanAccess::Notebook)
        }
        "connectStandalone" => {
            crate::providers::oauth(s, "ChatGPT", crate::providers::PlanAccess::Standalone)
        }
        "standaloneQuestion" => {
            let question = text(a, "text")?.trim();
            if question.is_empty() || question.chars().count() > 4000 || a["approved"] != true {
                return Err("Confirm the text to send to ChatGPT.".into());
            }
            crate::providers::send_approved_question(s, "ChatGPT", question).map(Value::String)
        }
        "models" => Ok(json!(models::inventory())),
        "downloadBundled" => crate::weights::download(s, a["label"].as_str()),
        "useInstalledModel" => crate::weights::use_installed(s, text(a, "label")?),
        "modelDownloadStatus" => Ok(crate::weights::status(s)),
        "importModel" => {
            if let Some(p) = rfd::FileDialog::new()
                .add_filter("GGUF model", &["gguf"])
                .pick_file()
            {
                crate::bundled::use_file(s, &p)
            } else {
                Ok(Value::Null)
            }
        }
        "startRuntime" => {
            models::start_ollama()?;
            Ok(Value::Null)
        }
        "model" => {
            let config = models::inventory()
                .into_iter()
                .find(|m| m["name"] == a["name"] && m["runtime"] == a["runtime"])
                .ok_or("That model is no longer available.")?;
            let start = std::time::Instant::now();
            models::infer(&config, "Reply with a single word.", "Ready?", 8)?;
            s.set("model", &config)?;
            s.set(
                "benchmark",
                &json!({"model":config,"ms":start.elapsed().as_millis()}),
            )?;
            Ok(config)
        }
        "mark" => {
            let pts = a["points"].as_array().ok_or("Draw your mark first.")?;
            if pts.len() < 2
                || pts.len() > 2048
                || !pts.iter().all(|p| {
                    p.as_array().is_some_and(|v| {
                        v.len() == 2
                            && v.iter()
                                .all(|c| c.as_f64().is_some_and(|n| (0.0..=1.0).contains(&n)))
                    })
                })
            {
                return Err("Draw one brushstroke inside the paper.".into());
            }
            s.set("mark", &a["points"])?;
            Ok(Value::Null)
        }
        "sheetPrivacy" => {
            let _lock = s.edit.lock().unwrap();
            let mut sheet = s.doc("sheet", ident(text(a, "id")?)?)?;
            sheet["private"] = json!(a["value"] == true);
            s.put("sheet", &sheet)?;
            Ok(Value::Null)
        }
        "retireEntry" => {
            let _lock = s.edit.lock().unwrap();
            let old = scroll::approved(s)?
                .into_iter()
                .find(|v| v["id"] == a["id"])
                .ok_or("This memory was already removed.")?;
            if old["text"] != a["text"] {
                return Err("This memory has changed. Read its current wording first.".into());
            }
            scroll::change_locked(s, "delete", a)
        }
        "editNote" => crate::memory::revise(s, a, false),
        "deleteNote" => crate::memory::revise(s, a, true),
        "closeNote" => crate::memory::close(s, text(a, "id")?),
        "autoListings" => {
            s.set("autoListings", &json!(a["value"] == true))?;
            Ok(Value::Null)
        }
        "searchWeb" => crate::conversation::confirm_search(s, a),
        "openWebSource" => {
            let chat = s.doc("chat", ident(text(a, "sheet")?)?)?;
            let turn = chat["turns"]
                .as_array()
                .and_then(|ts| ts.iter().find(|t| t["id"] == a["turn"]))
                .ok_or("Missing source.")?;
            let url = turn["web"]["sources"]
                .as_array()
                .and_then(|v| v.get(a["index"].as_u64()? as usize))
                .and_then(|v| v["url"].as_str())
                .filter(|u| crate::web_search::public_url(u))
                .ok_or("Missing web source.")?;
            std::process::Command::new("/usr/bin/open")
                .arg(url)
                .spawn()
                .msg()?;
            Ok(Value::Null)
        }
        "dismissImportOffer" => {
            s.set("importOffer", &json!(false))?;
            Ok(Value::Null)
        }
        "checkItem" => crate::conversation::check_item(s, a),
        "sheetImage" => crate::providers::image_data(s, a),
        "renderImage" => crate::providers::render_image(s, a),
        "readAttachment" => crate::attachments::read(a),
        "regenerate" => crate::conversation::regenerate(s, a, &mut |_| {}),
        "askSheet" => crate::conversation::ask(s, a),
        "saveSkill" => {
            let _edit = s.edit.lock().unwrap();
            crate::conversation::save_skill(s, a)
        }
        "removeSkill" => {
            let _edit = s.edit.lock().unwrap();
            let key = ident(text(a, "id")?)?;
            if let Some(v) = crate::conversation::skills(s)?
                .iter()
                .find(|v| v["id"] == key)
            {
                let path = s
                    .root
                    .join("scroll/skills")
                    .join(v["file"].as_str().ok_or("Missing skill file.")?);
                std::fs::remove_file(path).msg()?;
            }
            Ok(Value::Null)
        }
        "readCorrection" => crate::correction::read(s, text(a, "text")?, &a["context"]),
        "keepCorrection" => crate::correction::keep(s, text(a, "id")?, text(a, "text")?),
        "tryCorrection" => crate::correction::decide(s, text(a, "id")?, text(a, "question")?),
        "finish" => finish_setup(s, false),
        "addSource" => {
            let k = text(a, "id")?;
            let (_, path, label) = sources::locations()
                .into_iter()
                .find(|(id, p, _)| id == k && p.exists())
                .ok_or("Source unavailable.")?;
            register(s, k, &path, &label)
        }
        "messages" => {
            if a["consent"] != true {
                return Err("Choose whether to include your sent Messages.".into());
            }
            let path = sources::home().join("Library/Messages/chat.db");
            std::fs::File::open(&path).map_err(|_|"Allow Beside in System Settings → Privacy & Security → Full Disk Access, then try again.")?;
            register(s, "messages", &path, "Your sent Messages")
        }
        "pickSource" => {
            let folder = a["kind"] == "folder";
            let picker = rfd::FileDialog::new();
            let p = if folder {
                picker.pick_folder()
            } else {
                picker
                    .add_filter("Conversation exports", &["zip", "json"])
                    .pick_file()
            };
            if let Some(p) = p {
                let k = hash(&p.to_string_lossy())[..32].to_owned();
                register(
                    s,
                    &k,
                    &p,
                    p.file_name()
                        .and_then(|v| v.to_str())
                        .unwrap_or("Imported source"),
                )
            } else {
                Ok(Value::Null)
            }
        }
        "forget" => {
            if s.reading.load(std::sync::atomic::Ordering::SeqCst) {
                return Err("Wait for this reading to finish before removing its source.".into());
            }
            crate::forget::source(s, text(a, "id")?)?;
            Ok(Value::Null)
        }
        "read" => {
            if a["notify"] == true {
                crate::local::request_notifications();
            }
            let report = engine::read(s)?;
            if a["notify"] == true {
                crate::local::notify_ready();
            }
            Ok(report)
        }
        "enterDesk" => Ok(json!({"newDay":s.enter_desk(desk_day(a)?, a["shortcut"] == true)?})),
        "newSheet" => {
            let day = desk_day(a)?;
            let k = s.new_sheet()?;
            s.touch_desk(&k, day)?;
            Ok(json!(k))
        }
        "openSheet" => {
            let k = text(a, "id")?;
            let t = s.sheet(k)?;
            let day = desk_day(a)?;
            s.set("current", &json!(k))?;
            s.touch_desk(k, day)?;
            Ok(json!(t))
        }
        "save" => {
            let day = desk_day(a)?;
            let k = text(a, "id")?;
            s.save_sheet(k, text(a, "text")?)?;
            s.touch_desk(k, day)?;
            Ok(Value::Null)
        }
        "ghost" => {
            let draft = text(a, "text")?;
            if crate::plan::selected(&s.get("model")?) {
                let current = s.get("current")?;
                let sheet = a["sheet"]
                    .as_str()
                    .or(current.as_str())
                    .ok_or("Open a sheet first.")?;
                if crate::conversation::private_sheet(s, sheet)?
                    || crate::conversation::private_request(draft)
                    || crate::local::sensitive(draft)
                    || sources::audit(draft).is_none()
                {
                    return Ok(Value::Null);
                }
            }
            crate::ghost::suggest(s, draft)
        }
        "ghostShown" => crate::ghost::shown(s, a),
        "ghostEvent" => crate::ghost::resolve(s, a),
        "sealGuess" => {
            let k = text(a, "id")?;
            let question = s.sheet(k)?;
            if question.trim().len() < 8 {
                return Err("Write the decision on your sheet first.".into());
            }
            let _lock = s.edit.lock().unwrap();
            if s.list("sealed")?.iter().any(|v| v["sheet"] == k) {
                return Err("This sheet already has a sealed guess.".into());
            }
            seal_decision(
                s,
                k,
                &question,
                scroll::approved(s)?,
                crate::jobs::prompt(s),
            )
        }
        "breakSeal" => {
            let _lock = s.edit.lock().unwrap();
            let mut v = s.doc("sealed", text(a, "id")?)?;
            if !v["actual"].is_null() {
                return Ok(v);
            }
            let actual = sources::audit(text(a, "actual")?)
                .ok_or("Write your decision before opening the seal.")?;
            v["actual"] = json!(actual);
            v["opened"] = json!(now());
            s.put("sealed", &v)?;
            Ok(v)
        }
        "verdict" => {
            let _edit = s.edit.lock().unwrap();
            let v = s.doc("sealed", text(a, "id")?)?;
            if v["actual"].is_null() {
                return Err("Record your decision first.".into());
            }
            let right = a["right"].as_bool().ok_or("Choose a verdict.")?;
            if let Ok(prior) = s.doc("prediction", text(a, "id")?) {
                if prior["grade"] == if right { 3 } else { 0 } {
                    return Ok(Value::Null);
                }
                return Err("This verdict was already recorded.".into());
            }
            let private = v["localOnly"] == true
                || crate::conversation::private_sheet(s, v["sheet"].as_str().unwrap())?;
            sources::add(
                s,
                if private { "private-desk" } else { "desk" },
                v["sheet"].as_str().unwrap_or("sheet"),
                v["opened"].as_str().unwrap_or(""),
                v["question"].as_str().unwrap_or(""),
                v["actual"].as_str().unwrap_or(""),
            )?;
            s.put("prediction",&json!({"id":v["id"],"localOnly":private,"date":v["opened"],"category":"decisions","predictedAt":v["date"],"ruleRevisions":v["ruleRevisions"],"sources":v["sources"],"ruleIds":v["ruleIds"],"model":v["model"],"question":v["question"],"actual":v["actual"],"guess":v["guess"],"grade":if right{3}else{0},"scope":"live"}))?;
            Ok(Value::Null)
        }
        "stamp" | "edit" | "delete" | "create" => scroll::change(s, op, a),
        "dismiss" => {
            let k = text(a, "id")?;
            s.del("proposal", k)?;
            s.set(&format!("dismiss/{}", json!(k)), &json!(true))?;
            Ok(Value::Null)
        }
        "version" => {
            let mut v = s.doc("version", text(a, "id")?)?;
            let rows = v["entries"].as_array().cloned().unwrap_or_default();
            v["entries"] = json!(scroll::hydrate(s, rows)?);
            Ok(v)
        }
        "dismissMargin" => {
            let key = ident(text(a, "id")?)?;
            let _edit = s.edit.lock().unwrap();
            if !scroll::approved(s)?.iter().any(|r| {
                r["id"] == key
                    && r["section"] == "goals"
                    && (r["authored"] == true || r["status"] == "stamped")
            }) {
                return Err("This goal is no longer available.".into());
            }
            s.dismiss_margin(key)?;
            Ok(Value::Null)
        }
        "catalogOff" | "marginOff" | "autoStamp" => {
            s.set(op, &json!(a["value"].as_bool().unwrap_or(false)))?;
            Ok(Value::Null)
        }
        "connect" => seal::connect(
            s,
            text(a, "name")?,
            &sources::home(),
            &std::env::current_exe().msg()?,
        ),
        "policy" => {
            seal::policy(s, a)?;
            Ok(Value::Null)
        }
        "disconnect" => {
            seal::disconnect(s, text(a, "id")?)?;
            Ok(Value::Null)
        }
        "respond" => {
            let _lock = crate::agent_link::notebook_lock(s)?;
            let mut l = s.doc("log", text(a, "id")?)?;
            if l["tool"].as_str() != Some("beside_answer")
                || !matches!(
                    l["status"].as_str(),
                    Some("waiting" | "answered" | "reviewed")
                )
            {
                return Err("This call does not need a response.".into());
            }
            let reply = sources::audit(text(a, "answer")?).ok_or("Write a response.")?;
            if let Some(guess) = l["shadow"].as_str() {
                s.put("prediction",&json!({"id":l["id"],"category":"agents","date":now(),"scope":"live","model":"agent preference record","agent":l["agent"],"question":l["question"],"guess":guess,"actual":reply,"probability":l["confidence"],"grade":if guess==reply{3}else{0}}))?;
            }
            sources::add(
                s,
                "seal",
                text(&l, "id")?,
                &now(),
                text(&l, "question")?,
                &reply,
            )?;
            l["human"] = json!(reply);
            l["status"] = json!("reviewed");
            s.put("log", &l)?;
            Ok(Value::Null)
        }
        "surprise" => crate::mirror::respond(s, a),
        "exports" => crate::exports::find(s, &sources::home().join("Downloads")),
        "acceptExport" => {
            crate::exports::accept(s, &sources::home().join("Downloads"), text(a, "path")?)
        }
        "cancelExport" => crate::exports::cancel(s),
        "exportLink" => {
            let opened = std::process::Command::new("/usr/bin/open")
                .arg("https://privacy.openai.com/")
                .status()
                .msg()?;
            if !opened.success() {
                return Err("Couldn’t open the export page.".into());
            }
            crate::exports::request(s)
        }
        "planUsageSettings" => {
            std::process::Command::new("/usr/bin/open")
                .arg("https://chatgpt.com/settings/usage")
                .spawn()
                .msg()?;
            Ok(Value::Null)
        }
        "openFolder" => {
            std::process::Command::new("/usr/bin/open")
                .arg(&s.root)
                .spawn()
                .msg()?;
            Ok(Value::Null)
        }
        _ => Err("Unknown notebook action.".into()),
    }
}
pub fn register(s: &Store, key: &str, path: &Path, label: &str) -> Res<Value> {
    let v = json!({"id":key,"label":label,"path":path.to_string_lossy(),"added":now()});
    s.put("source", &v)?;
    Ok(v)
}

// Caller holds the notebook edit lock.
pub(crate) fn seal_decision(
    s: &Store,
    k: &str,
    question: &str,
    rules: Vec<Value>,
    prompt: &str,
) -> Res<Value> {
    let q = sources::audit(question).ok_or("This passage stays on the sheet.")?;
    let mut model = s.get("model")?;
    let private = crate::conversation::private_sheet(s, k)?;
    if private && crate::plan::selected(&model) {
        model = crate::conversation::local_model(s)
            .ok_or("Connect a local model for this private sheet.")?;
    }
    let support = engine::select_rules(s, &model, &q, rules);
    let guess = engine::predict_ranked(s, &model, &q, &support, prompt)?;
    let v = json!({"localOnly":private,"ruleRevisions":crate::mirror::rule_revisions(&support),"ruleIds":support.iter().map(|r|r["id"].clone()).collect::<Vec<_>>(),"sources":support.iter().flat_map(|r|r["sources"].as_array().into_iter().flatten()).collect::<Vec<_>>(),"id":id(),"sheet":k,"question":q,"guess":guess,"date":now(),"model":model["name"],"actual":null});
    s.put("sealed", &v)?;
    Ok(json!({"id":v["id"]}))
}
