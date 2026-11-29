use crate::store::{atomic, Msg, Res};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone)]
pub(crate) struct Notebook {
    pub root: PathBuf,
    pub legacy: bool,
}

impl Notebook {
    pub fn at(root: PathBuf) -> Self {
        let legacy =
            !root.join(".beside/moments.db").is_file() && root.join(".sumi/moments.db").is_file();
        Self { root, legacy }
    }
    pub fn private(&self) -> PathBuf {
        self.root
            .join(if self.legacy { ".sumi" } else { ".beside" })
    }
    pub fn exists(&self) -> bool {
        self.private().join("moments.db").is_file()
    }
    pub fn memory_service(&self) -> &'static str {
        if self.legacy {
            "studio.sumi.memory"
        } else {
            "studio.beside.memory"
        }
    }
}

fn choices(home: &Path) -> impl Iterator<Item = (String, Notebook)> + '_ {
    ["Beside", "Sumi"].into_iter().flat_map(move |folder| {
        [false, true].into_iter().filter_map(move |legacy| {
            let book = Notebook {
                root: home.join(folder),
                legacy,
            };
            book.exists().then(|| {
                (
                    format!("{folder}-{}", if legacy { "earlier" } else { "current" }),
                    book,
                )
            })
        })
    })
}

fn selection(home: &Path) -> PathBuf {
    home.join("Library/Application Support/studio.beside.notebook/active-notebook")
}

pub fn default(home: &Path) -> Notebook {
    let selected = fs::read_to_string(selection(home)).unwrap_or_default();
    choices(home)
        .find(|(id, _)| *id == selected)
        .or_else(|| choices(home).next())
        .map(|(_, book)| book)
        .unwrap_or_else(|| Notebook::at(home.join("Beside")))
}

pub fn alternatives(home: &Path, active: &Notebook) -> Vec<Value> {
    if !choices(home).any(|(_, book)| book.root == active.root && book.legacy == active.legacy) {
        return vec![];
    }
    choices(home).filter(|(_,book)| book.root != active.root || book.legacy != active.legacy)
        .map(|(id,book)| json!({"id":id,"path":book.private(),"label": if book.legacy { "Open earlier notebook" } else { "Open current notebook" }})).collect()
}

pub fn select(home: &Path, id: &str) -> Res<()> {
    if !choices(home).any(|(known, _)| known == id) {
        return Err("That notebook is no longer available.".into());
    }
    let path = selection(home);
    fs::create_dir_all(path.parent().unwrap()).msg()?;
    atomic(&path, id.as_bytes())
}
