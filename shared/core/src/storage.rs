use crate::domain::PersistedState;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
}

pub trait StateStore: Send + Sync {
    fn load(&self) -> Result<PersistedState, StorageError>;
    fn save(&self, state: &PersistedState) -> Result<(), StorageError>;
}

pub struct JsonFileStore {
    path: PathBuf,
}

impl JsonFileStore {
    pub fn new(path: impl AsRef<Path>) -> Self {
        Self {
            path: path.as_ref().to_path_buf(),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl StateStore for JsonFileStore {
    fn load(&self) -> Result<PersistedState, StorageError> {
        if !self.path.exists() {
            return Ok(PersistedState::new_default());
        }
        let content = fs::read_to_string(&self.path)?;
        let parsed: PersistedState = serde_json::from_str(&content)?;
        Ok(parsed)
    }

    fn save(&self, state: &PersistedState) -> Result<(), StorageError> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let serialized = serde_json::to_string_pretty(state)?;
        let tmp_path = self.path.with_extension("json.tmp");
        let mut temporary = fs::File::create(&tmp_path)?;
        temporary.write_all(serialized.as_bytes())?;
        temporary.sync_all()?;
        drop(temporary);
        // std::fs::rename replaces an existing file on both supported platforms.
        // Never unlink the last good state: a failed replace must leave it intact.
        fs::rename(&tmp_path, &self.path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_replacement_never_exposes_missing_or_partial_json() {
        use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
        let dir=std::env::temp_dir().join(format!("dearping-atomic-{}",uuid::Uuid::new_v4()));
        let file=dir.join("state.json");let store=JsonFileStore::new(&file);
        let mut state=PersistedState::new_default();store.save(&state).unwrap();
        let stop=Arc::new(AtomicBool::new(false));let reader_stop=stop.clone();let reader_path=file.clone();
        let reader=std::thread::spawn(move||{
            let mut reads=0;
            while !reader_stop.load(Ordering::Relaxed) {
                let bytes=fs::read(&reader_path).expect("the previous state must remain available during replacement");
                serde_json::from_slice::<PersistedState>(&bytes).expect("readers must only see complete JSON");reads+=1;
            }
            reads
        });
        for i in 0..100 { state.profile.display_name=format!("Revision {i}");store.save(&state).unwrap(); }
        stop.store(true,Ordering::Relaxed);assert!(reader.join().unwrap()>0);
        assert_eq!(store.load().unwrap().profile.display_name,"Revision 99");
        // Failure to create the temporary output leaves the last good state intact.
        fs::create_dir(file.with_extension("json.tmp")).unwrap();
        state.profile.display_name="Must not replace".into();assert!(store.save(&state).is_err());
        assert_eq!(store.load().unwrap().profile.display_name,"Revision 99");
        assert!(dir.starts_with(std::env::temp_dir()));fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn json_file_store_round_trip() {
        let dir = std::env::temp_dir().join(format!("dearping-test-{}", uuid::Uuid::new_v4()));
        let file = dir.join("state.json");
        let store = JsonFileStore::new(&file);

        let mut state = PersistedState::new_default();
        state.profile.display_name = "CR".to_string();
        state.autostart_enabled = false;
        state.preferences.auto_expand_popup = false;
        store.save(&state).unwrap();

        let loaded = store.load().unwrap();
        assert_eq!(loaded.profile.display_name, "CR");
        assert!(!loaded.autostart_enabled);
        assert!(!loaded.preferences.auto_expand_popup);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn first_launch_and_missing_settings_default_to_enabled() {
        let dir = std::env::temp_dir().join(format!("dearping-defaults-{}", uuid::Uuid::new_v4()));
        let store = JsonFileStore::new(dir.join("state.json"));
        let initial = store.load().unwrap();
        assert!(initial.autostart_enabled);
        assert!(initial.preferences.auto_expand_popup);

        let mut legacy = serde_json::to_value(initial).unwrap();
        legacy.as_object_mut().unwrap().remove("autostart_enabled");
        legacy["preferences"].as_object_mut().unwrap().remove("auto_expand_popup");
        fs::create_dir_all(&dir).unwrap();
        fs::write(store.path(), serde_json::to_vec(&legacy).unwrap()).unwrap();
        let loaded = store.load().unwrap();
        assert!(loaded.autostart_enabled);
        assert!(loaded.preferences.auto_expand_popup);

        legacy.as_object_mut().unwrap().remove("preferences");
        fs::write(store.path(), serde_json::to_vec(&legacy).unwrap()).unwrap();
        assert!(store.load().unwrap().preferences.auto_expand_popup);
        let _ = fs::remove_dir_all(&dir);
    }
}
