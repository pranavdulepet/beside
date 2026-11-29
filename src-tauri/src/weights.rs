use crate::store::*;
use ring::digest::{Context, SHA256};
use serde_json::{json, Value};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::Duration,
};

struct Tier {
    ram: u64,
    label: &'static str,
    repo: &'static str,
    revision: &'static str,
    file: &'static str,
    size: u64,
    sha: &'static str,
}
const TIERS: [Tier; 4] = [
    Tier {
        ram: 32,
        label: "Inkling 2 Mini",
        repo: "unsloth/Inkling-2-Mini-GGUF",
        revision: "45fd08764f2b0bf16b03a5483a80e5c7aaec8772",
        file: "Inkling-2-Mini-UD-IQ3_XXS.gguf",
        size: 11663310784,
        sha: "fd9ccedae17c1bb89744612fbb46730b5275f2a342133d0419776bd1ae311657",
    },
    Tier {
        ram: 32,
        label: "Inkling 2 Mini (4-bit)",
        repo: "unsloth/Inkling-2-Mini-GGUF",
        revision: "45fd08764f2b0bf16b03a5483a80e5c7aaec8772",
        file: "Inkling-2-Mini-UD-Q4_K_M.gguf",
        size: 16610544608,
        sha: "78fcedcf93c5d1bfe83e225513b71392bb52259be0eaa5f8899c856a2e5834ae",
    },
    Tier {
        ram: 16,
        label: "Gemma 4 12B",
        repo: "google/gemma-4-12B-it-qat-q4_0-gguf",
        revision: "29d097773436b69ff9feafd636ab4cf873786537",
        file: "gemma-4-12b-it-qat-q4_0.gguf",
        size: 6975879296,
        sha: "93567e57a8fe10b23569b9d9ec38cd005deedf71e29477c421a4b83f418a538b",
    },
    Tier {
        ram: 8,
        label: "Gemma 4 E2B",
        repo: "ggml-org/gemma-4-E2B-it-GGUF",
        revision: "2a8538c2e2d4687953a86c422c7c623cfd022880",
        file: "gemma-4-E2B-it-Q4_0.gguf",
        size: 2841481184,
        sha: "8e30dff3ac4c8434c49a7036fa15564bdbb6044e42bf04550bf1a096ad7e6a52",
    },
];

// A new notebook may reuse the published weights from a standard Beside
// installation. Never scan user folders or open the other notebook's database.
fn installed_copy(root: &Path, home: &Path, tier: &Tier) -> Option<PathBuf> {
    let home = home.canonicalize().ok()?;
    let current = root.canonicalize().ok()?;
    for folder in ["Beside","Sumi"] {
        let notebook=home.join(folder);
        if notebook==current {continue;}
        for namespace in [".beside",".sumi"] {
            let file=notebook.join(namespace).join("models").join(tier.file);
            if file.canonicalize().ok().as_ref()==Some(&file)
                && file.metadata().is_ok_and(|m| m.is_file() && m.len()==tier.size) { return Some(file); }
        }
    }
    None
}

pub fn use_installed(s: &Store, label: &str) -> Res<Value> {
    let tier = TIERS
        .iter()
        .find(|t| t.label == label)
        .ok_or("Choose an available local model.")?;
    let file = installed_copy(&s.root, &crate::sources::home(), tier)
        .ok_or("The installed model has moved. Choose its file again.")?;
    if crate::local::fit(s)["memory"].as_u64().unwrap_or(0) < tier.ram * 1_073_741_824 {
        return Err(format!("{} needs {} GB of memory.", tier.label, tier.ram));
    }
    if !spec(s, tier, "").valid(&file)? {
        return Err("The installed model did not match its publisher’s checksum. Download a fresh copy or choose your model file.".into());
    }
    crate::bundled::use_file(s, &file)
}

fn choices(s: &Store) -> Vec<Value> {
    let fit = crate::local::fit(s);
    TIERS.iter().map(|t|{
        let model=spec(s,t,"");let saved=model.saved();
        json!({"label":t.label,"file":t.file,"bytes":saved,"total":t.size,"ram":t.ram,
            "fits":fit["memory"].as_u64().unwrap_or(0)>=t.ram*1_073_741_824,
            "required":t.size.saturating_sub(saved)+RESERVE,"cached":model.dest.metadata().is_ok_and(|m|m.len()==t.size),
            "installedCopy":installed_copy(&s.root,&crate::sources::home(),t).is_some()})
    }).collect()
}
const RESERVE: u64 = 3_000_000_000;

struct Download<'a> {
    dest: PathBuf,
    url: &'a str,
    size: u64,
    sha: &'a str,
}
impl Download<'_> {
    fn partial(&self) -> PathBuf {
        self.dest.with_extension("gguf.partial")
    }
    fn saved(&self) -> u64 {
        fs::metadata(self.partial())
            .ok()
            .map(|m| m.len())
            .filter(|n| *n <= self.size)
            .unwrap_or(0)
    }
    fn valid(&self, path: &Path) -> Res<bool> {
        let mut file = match File::open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e.to_string()),
        };
        if file.metadata().msg()?.len() != self.size {
            return Ok(false);
        }
        let mut digest = Context::new(&SHA256);
        let mut buffer = vec![0; 1024 * 1024];
        loop {
            let bytes = file.read(&mut buffer).msg()?;
            if bytes == 0 {
                break;
            }
            digest.update(&buffer[..bytes]);
        }
        Ok(hex::encode(digest.finish().as_ref()) == self.sha)
    }
    fn acquire(&self, free: u64) -> Res<()> {
        let dir = self.dest.parent().ok_or("Missing model directory.")?;
        fs::create_dir_all(dir).msg()?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .mode(0o600)
            .open(dir.join(".download.lock"))
            .msg()?;
        lock.try_lock().map_err(|error| match error {
            std::fs::TryLockError::WouldBlock => {
                "A model download is already in progress in this notebook.".to_string()
            }
            std::fs::TryLockError::Error(error) => error.to_string(),
        })?;
        let result = self.acquire_locked(free);
        // Children spawned during a download may briefly inherit the open descriptor.
        lock.unlock().msg()?;
        result
    }
    fn acquire_locked(&self, free: u64) -> Res<()> {
        if self.valid(&self.dest)? {
            return Ok(());
        }
        let partial = self.partial();
        if self.valid(&partial)? {
            return fs::rename(partial, &self.dest).msg();
        }
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .mode(0o600)
            .open(&partial)
            .msg()?;
        let mut offset = file.metadata().msg()?.len();
        if offset >= self.size {
            file.set_len(0).msg()?;
            offset = 0;
        }
        let required = self.size - offset + RESERVE;
        if free < required {
            return Err(format!(
                "Free {:.2} GB more on the notebook’s volume to finish the download.",
                (required - free) as f64 / 1e9
            ));
        }
        let client = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(15))
            .timeout_read(Duration::from_secs(90))
            .build();
        let mut request = client.get(self.url).set("Accept-Encoding", "identity");
        if offset > 0 {
            request = request.set("Range", &format!("bytes={offset}-"));
        }
        let response = request
            .call()
            .map_err(|_| "The download was interrupted. Retry to continue from the saved bytes.")?;
        match response.status() {
            206 => {
                let expected = format!("bytes {offset}-{}/{}", self.size - 1, self.size);
                if response.header("Content-Range") != Some(expected.as_str()) {
                    return Err("The server returned a different byte range. Retry to continue the download.".into());
                }
                file.seek(SeekFrom::Start(offset)).msg()?;
            }
            200 => {
                // Some mirrors ignore Range. Start from their complete response.
                file.set_len(0).msg()?;
                offset = 0;
            }
            _ => return Err("The server did not return model weights.".into()),
        }
        let mut input = response.into_reader();
        let mut buf = [0; 65536];
        loop {
            let n = input.read(&mut buf).map_err(|_| {
                "The download was interrupted. Retry to continue from the saved bytes."
            })?;
            if n == 0 {
                break;
            }
            if offset + n as u64 > self.size {
                file.set_len(0).msg()?;
                return Err("The download exceeds the model’s published size.".into());
            }
            file.write_all(&buf[..n]).msg()?;
            offset += n as u64;
        }
        if offset < self.size {
            return Err(
                "The download was interrupted. Retry to continue from the saved bytes.".into(),
            );
        }
        file.sync_all().msg()?;
        if !self.valid(&partial)? {
            fs::remove_file(&partial).msg()?;
            return Err("The model checksum did not match. Retry to download a fresh copy.".into());
        }
        fs::rename(&partial, &self.dest).msg()
    }
}
fn spec<'a>(s: &Store, t: &Tier, url: &'a str) -> Download<'a> {
    Download {
        dest: s.private().join("models").join(t.file),
        url,
        size: t.size,
        sha: t.sha,
    }
}
const PROJECTOR: Tier = Tier {
    ram: 32,
    label: "Inkling vision",
    repo: "unsloth/Inkling-2-Mini-GGUF",
    revision: "45fd08764f2b0bf16b03a5483a80e5c7aaec8772",
    file: "mmproj-F16.gguf",
    size: 639348160,
    sha: "3bff75ffeb2d6e0371ba7bd42e30d26a7d98aea681fa44b03b5a20891cfa2c5f",
};
pub fn projector(s: &Store, model: &Value) -> Option<PathBuf> {
    let path = Path::new(model["path"].as_str()?);
    if !path
        .file_name()?
        .to_string_lossy()
        .to_lowercase()
        .contains("inkling-2-mini")
    {
        return None;
    }
    [
        spec(s, &PROJECTOR, "").dest,
        path.parent()?.join(PROJECTOR.file),
    ]
    .into_iter()
    .find(|p| p.metadata().is_ok_and(|m| m.len() == PROJECTOR.size))
}
pub fn vision_installed(s: &Store) -> bool {
    let dest = spec(s, &PROJECTOR, "").dest;
    dest.metadata()
        .is_ok_and(|m| m.is_file() && m.len() == PROJECTOR.size)
}
pub fn vision(s: &Store) -> Res<Value> {
    let url = format!(
        "https://huggingface.co/{}/resolve/{}/{}",
        PROJECTOR.repo, PROJECTOR.revision, PROJECTOR.file
    );
    let file = spec(s, &PROJECTOR, &url);
    file.acquire(crate::local::free_bytes(&s.root))?;
    Ok(json!(true))
}
const EMBEDDING: Tier = Tier {
    ram: 8,
    label: "EmbeddingGemma 300M",
    repo: "ggml-org/embeddinggemma-300M-GGUF",
    revision: "0f741b5a6585bd53aeb15cd1372c56f2a0f65e12",
    file: "embeddinggemma-300M-Q8_0.gguf",
    size: 333590944,
    sha: "b5ce9d77a3fc4b3b39ccb5643c36777911cc4eb46a66962eadfa3f5f60490d63",
};

pub fn embedding_installed(s: &Store) -> Option<(PathBuf, String)> {
    let dest = spec(s, &EMBEDDING, "").dest;
    let candidate = if dest.metadata().is_ok_and(|m| m.is_file() && m.len() == EMBEDDING.size) {
        Some(dest)
    } else {
        installed_copy(&s.root, &crate::sources::home(), &EMBEDDING)
    }?;
    Some((candidate, format!("beside-jl1-{}", EMBEDDING.sha)))
}

pub fn install_embedding(s: &Store) -> Res<Value> {
    if let Some((existing, _)) = embedding_installed(s) {
        let dest = spec(s, &EMBEDDING, "").dest;
        if existing == dest && spec(s, &EMBEDDING, "").valid(&dest)? {
            return Ok(json!({"installed": true, "label": EMBEDDING.label}));
        }
    }
    let url = format!(
        "https://huggingface.co/{}/resolve/{}/{}",
        EMBEDDING.repo, EMBEDDING.revision, EMBEDDING.file
    );
    let file = spec(s, &EMBEDDING, &url);
    file.acquire(crate::local::free_bytes(&s.root))?;
    Ok(json!({"installed": true, "label": EMBEDDING.label}))
}

pub fn status(s: &Store) -> Value {
    let items = choices(s);
    let mut primary = items
        .iter()
        .find(|m| m["fits"] == true)
        .or_else(|| items.last())
        .unwrap()
        .clone();
    primary["choices"] = json!(items);
    let emb = spec(s, &EMBEDDING, "");
    primary["embedding"] = json!({
        "label": EMBEDDING.label,
        "bytes": emb.saved(),
        "total": EMBEDDING.size,
        "installed": embedding_installed(s).is_some(),
    });
    let vis = spec(s, &PROJECTOR, "");
    primary["vision"] = json!({
        "label": PROJECTOR.label,
        "bytes": vis.saved(),
        "total": PROJECTOR.size,
        "installed": vision_installed(s),
    });
    primary
}
pub fn download(s: &Store, label: Option<&str>) -> Res<Value> {
    let current = status(s);
    let label = label.or(current["label"].as_str()).unwrap_or("");
    let t = TIERS
        .iter()
        .find(|t| t.label == label)
        .ok_or("Choose an available local model.")?;
    if !current["choices"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["label"] == label && m["fits"] == true)
    {
        return Err(format!(
            "{} needs {} GB of memory. Choose an installed model or connect a provider.",
            t.label, t.ram
        ));
    }
    let remote = if t.repo == PROJECTOR.repo {
        format!("Mainline_Support/{}_file", t.file)
    } else {
        t.file.into()
    };
    let url = format!(
        "https://huggingface.co/{}/resolve/{}/{}",
        t.repo, t.revision, remote
    );
    let model = spec(s, t, &url);
    model.acquire(crate::local::free_bytes(&s.root))?;
    crate::bundled::use_file(s, &model.dest)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundled_tiers_cover_8gb_macs_with_valid_digests() {
        assert!(TIERS.iter().any(|t| t.ram <= 8));
        for tier in TIERS.iter().chain([&PROJECTOR, &EMBEDDING]) {
            assert_eq!(tier.sha.len(), 64, "invalid sha length for {}", tier.label);
            assert!(tier.sha.bytes().all(|b| b.is_ascii_hexdigit()));
            assert!(tier.size > 0);
        }
    }

    #[test]
    fn reused_weights_are_limited_to_known_regular_files_and_require_the_published_digest() {
        let home = tempfile::tempdir().unwrap();
        let current = home.path().join("new");
        let previous = home.path().join("Beside/.beside/models");
        std::fs::create_dir_all(&current).unwrap();
        std::fs::create_dir_all(&previous).unwrap();
        let tier = Tier {ram: 1, label: "Test", repo: "test", revision: "a", file: "weights.gguf", size: 4,
            sha: "b83633aa785344791618f2fddf131b010ea04912a60430760b070bad293f65bd"};
        let path = previous.join(tier.file);
        std::fs::write(&path, b"test").unwrap();
        assert_eq!(installed_copy(&current, home.path(), &tier), path.canonicalize().ok());
        let expected = Download {dest: path.clone(), url: "", size: tier.size, sha: tier.sha};
        assert!(!expected.valid(&path).unwrap());
        std::fs::write(&path, b"GGUF").unwrap();
        assert!(expected.valid(&path).unwrap());
        assert!(installed_copy(&home.path().join("Beside"), home.path(), &tier).is_none());
        let other = home.path().join("other.gguf");
        std::fs::rename(&path, &other).unwrap();
        std::os::unix::fs::symlink(&other, &path).unwrap();
        assert!(installed_copy(&current, home.path(), &tier).is_none());
    }

    #[test]
    fn complete_partial_is_verified_before_reuse() {
        let dir = tempfile::tempdir().unwrap();
        let digest = hash("GGUFexample");
        let model = Download {
            dest: dir.path().join("test.gguf"),
            url: "unused",
            size: 11,
            sha: &digest,
        };
        fs::write(&model.dest, b"GGUFcorrupt").unwrap();
        fs::write(model.partial(), b"GGUFexample").unwrap();
        model.acquire(0).unwrap();
        assert_eq!(fs::read(&model.dest).unwrap(), b"GGUFexample");
        assert!(!model.partial().exists());
        let other = File::open(dir.path().join(".download.lock")).unwrap();
        other.lock().unwrap();
        assert!(model
            .acquire(0)
            .unwrap_err()
            .contains("already in progress"));
        other.unlock().unwrap();
        model.acquire(0).unwrap();
        fs::write(&model.dest, b"GGUFcorrupt").unwrap();
        assert!(model.acquire(0).unwrap_err().contains("Free "));
    }

    #[test]
    #[ignore = "Reads model ranges from a temporary loopback HTTP server"]
    fn resumable_model_download_handles_short_invalid_and_ignored_ranges() {
        use tiny_http::{Header, Response, Server};
        let dir = tempfile::tempdir().unwrap();
        let server = Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}/weights", server.server_addr());
        let digest = hash("GGUFexample");
        let model = Download {
            dest: dir.path().join("test.gguf"),
            url: &url,
            size: 11,
            sha: &digest,
        };
        let file = model.partial();
        let download = |expected: Option<&str>, status: u16, range: Option<&str>, body: &str| {
            std::thread::scope(|scope| {
                let handler = scope.spawn(|| {
                    let req = server
                        .recv_timeout(Duration::from_secs(5))
                        .unwrap()
                        .expect("Expected a download");
                    assert_eq!(
                        req.headers()
                            .iter()
                            .find(|h| h.field.equiv("Range"))
                            .map(|h| h.value.as_str()),
                        expected
                    );
                    let mut r = Response::from_string(body).with_status_code(status);
                    if let Some(range) = range {
                        r.add_header(Header::from_bytes("Content-Range", range).unwrap());
                    }
                    req.respond(r).unwrap();
                });
                let result = model.acquire(RESERVE + 11);
                handler.join().unwrap();
                result
            })
        };
        assert!(download(None, 200, None, "GGUF").is_err());
        assert_eq!(fs::read(&file).unwrap(), b"GGUF");
        assert!(download(Some("bytes=4-"), 206, Some("bytes 2-10/11"), "corrupted").is_err());
        assert_eq!(fs::read(&file).unwrap(), b"GGUF");
        download(Some("bytes=4-"), 206, Some("bytes 4-10/11"), "example").unwrap();
        assert_eq!(fs::read(&model.dest).unwrap(), b"GGUFexample");
        fs::write(&model.dest, b"GGUFcorrupt").unwrap();
        fs::write(&file, b"GG").unwrap();
        assert!(download(Some("bytes=2-"), 200, None, "GGUFinvalid").is_err());
        assert!(!file.exists());
        fs::write(&file, b"GG").unwrap();
        download(Some("bytes=2-"), 200, None, "GGUFexample").unwrap();
        assert_eq!(fs::read(&model.dest).unwrap(), b"GGUFexample");
    }
}
