//! Small JSON files in the user's config folder (saved scanners, later presets and settings).

use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::Result;

/// A value mirrored to a JSON file. A missing or unreadable file gives the default value
/// (an unreadable one is kept aside as `<name>.broken` rather than overwritten silently).
pub struct JsonFile<T> {
    path: Option<PathBuf>,
    value: Mutex<T>,
}

impl<T: Serialize + DeserializeOwned + Default + Clone> JsonFile<T> {
    /// `None` keeps the value in memory only (tests).
    pub fn new(path: Option<PathBuf>) -> Self {
        let value = path.as_ref().map(load).unwrap_or_default();
        Self { path, value: Mutex::new(value) }
    }

    pub fn get(&self) -> T {
        self.value.lock().unwrap().clone()
    }

    /// Change the value and write it out atomically.
    pub fn update(&self, f: impl FnOnce(&mut T)) -> Result<()> {
        let mut v = self.value.lock().unwrap();
        f(&mut v);
        if let Some(path) = &self.path {
            if let Some(dir) = path.parent() {
                fs::create_dir_all(dir)?;
            }
            let tmp = path.with_extension("json.tmp");
            fs::write(&tmp, serde_json::to_vec_pretty(&*v)?)?;
            fs::rename(tmp, path)?;
        }
        Ok(())
    }
}

fn load<T: DeserializeOwned + Default>(path: &PathBuf) -> T {
    let Ok(bytes) = fs::read(path) else { return T::default() };
    match serde_json::from_slice(&bytes) {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!("{} is unreadable ({e}); starting fresh", path.display());
            let _ = fs::rename(path, path.with_extension("json.broken"));
            T::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_survives_a_broken_file() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("sub/list.json");
        let f: JsonFile<Vec<String>> = JsonFile::new(Some(p.clone()));
        f.update(|v| v.push("a".into())).unwrap();
        assert_eq!(JsonFile::<Vec<String>>::new(Some(p.clone())).get(), vec!["a"]);
        fs::write(&p, "{ not json").unwrap();
        assert!(JsonFile::<Vec<String>>::new(Some(p.clone())).get().is_empty());
        assert!(p.with_extension("json.broken").exists());
    }
}
