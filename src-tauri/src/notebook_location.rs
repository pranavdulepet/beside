use crate::store::Res;
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub(crate) struct Notebook {
    pub root: PathBuf,
}

impl Notebook {
    pub fn at(root: PathBuf) -> Self {
        Self { root }
    }
    pub fn private(&self) -> PathBuf {
        self.root.join(".beside")
    }
    pub fn exists(&self) -> bool {
        self.private().join("moments.db").is_file()
    }
    pub fn memory_service(&self) -> &'static str {
        "studio.beside.memory"
    }
}

pub fn default(home: &Path) -> Notebook {
    Notebook::at(home.join("Beside"))
}

pub fn alternatives(_home: &Path, _active: &Notebook) -> Vec<Value> {
    vec![]
}

pub fn select(_home: &Path, _id: &str) -> Res<()> {
    Err("That notebook is no longer available.".into())
}
