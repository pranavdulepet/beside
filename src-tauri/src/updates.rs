use crate::store::{Msg, Res};
use serde_json::Value;
use std::{io::Read, time::Duration};
use tauri::menu::{Menu, MenuItem};

const LATEST: &str = "https://api.github.com/repos/pranavdulepet/beside/releases/latest";
pub const DOWNLOAD: &str =
    "https://github.com/pranavdulepet/beside/releases/latest/download/Beside-macOS.zip";

fn version(value: &str) -> Option<[u32; 3]> {
    let mut fields = value.split('.');
    let a = fields.next()?.parse().ok()?;
    let b = fields.next()?.parse().ok()?;
    let c = fields.next()?.parse().ok()?;
    fields.next().is_none().then_some([a, b, c])
}

fn available(release: &Value, installed: &str) -> Option<String> {
    if release["draft"] != false || release["prerelease"] != false {
        return None;
    }
    let name = release["tag_name"].as_str()?.strip_prefix("mac-")?;
    let next = version(name)?;
    if next <= version(installed)?
        || name != format!("{}.{}.{}", next[0], next[1], next[2])
        || !release["assets"]
            .as_array()?
            .iter()
            .any(|asset| asset["name"] == "Beside-macOS.zip" && asset["state"] == "uploaded")
    {
        return None;
    }
    Some(name.to_owned())
}

fn check(client: &ureq::Agent) -> Res<Option<String>> {
    let response = client
        .get(LATEST)
        .set("Accept", "application/vnd.github+json")
        .set("User-Agent", "Beside")
        .call()
        .msg()?;
    let release = serde_json::from_reader(response.into_reader().take(256 * 1024)).msg()?;
    Ok(available(&release, env!("CARGO_PKG_VERSION")))
}

pub fn watch(menu: Menu<tauri::Wry>, item: MenuItem<tauri::Wry>) {
    std::thread::spawn(move || {
        let client = ureq::AgentBuilder::new()
            .redirects(0)
            .timeout(Duration::from_secs(8))
            .build();
        let mut shown = false;
        while !crate::quitting() {
            if let Ok(next) = check(&client) {
                match next {
                    Some(next) => {
                        if item.set_text(format!("Beside {next} available…")).is_ok() && !shown {
                            if let Ok(items) = menu.items() {
                                shown = menu.insert(&item, items.len().saturating_sub(1)).is_ok();
                            }
                        }
                    }
                    None if shown => {
                        if menu.remove(&item).is_ok() {
                            shown = false;
                        }
                    }
                    None => {}
                }
            }
            std::thread::sleep(Duration::from_secs(12 * 60 * 60));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_newer_public_mac_releases_with_a_download_are_shown() {
        let mut release = json!({
            "draft": false, "prerelease": false, "tag_name": "mac-1.4.10",
            "assets": [{"name": "Beside-macOS.zip", "state": "uploaded"}]
        });
        assert_eq!(available(&release, "1.4.9").as_deref(), Some("1.4.10"));
        assert_eq!(available(&release, "1.4.10"), None);
        assert_eq!(available(&release, "1.5.0"), None);
        for key in ["draft", "prerelease"] {
            release[key] = json!(true);
            assert_eq!(available(&release, "1.4.9"), None);
            release[key] = json!(false);
        }
        for tag in ["mac-1.4.10-beta", "docs-1.4.10", "mac-1.04.10"] {
            release["tag_name"] = json!(tag);
            assert_eq!(available(&release, "1.4.9"), None);
        }
        release["tag_name"] = json!("mac-1.4.10");
        release["assets"][0]["state"] = json!("new");
        assert_eq!(available(&release, "1.4.9"), None);
    }
}
