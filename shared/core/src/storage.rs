use crate::domain::PersistedState;
use std::fs;
use std::io::{self, Read, Write};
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

    fn existing_state(&self) -> io::Result<Option<fs::Metadata>> {
        match retry_state_contention(|| fs::symlink_metadata(&self.path)) {
            Ok(metadata) => {
                check_state_file(&metadata)?;
                Ok(Some(metadata))
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }
}

impl StateStore for JsonFileStore {
    fn load(&self) -> Result<PersistedState, StorageError> {
        // A concurrent save can atomically replace the directory entry between
        // lookup and open. Retry that race without following a replacement link.
        let mut found_state = false;
        for _ in 0..16 {
            let Some(entry) = self.existing_state()? else {
                if found_state { continue; }
                return Ok(PersistedState::new_default());
            };
            found_state = true;
            let mut file = match retry_state_contention(|| open_existing_state(&self.path)) {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error.into()),
            };
            let opened = file.metadata()?;
            check_state_file(&opened)?;
            if !same_state_file(&entry, &opened) { continue; }

            let mut content = String::new();
            file.read_to_string(&mut content)?;
            let parsed = serde_json::from_str(&content)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if opened.permissions().mode() & 0o7777 != 0o600 {
                    // Only repair a valid legacy state, still named here and
                    // without aliases. Use the checked handle for the change.
                    let Some(current) = self.existing_state()? else { continue; };
                    let held = file.metadata()?;
                    check_state_file(&held)?;
                    if !same_state_file(&current, &held) { continue; }
                    file.set_permissions(fs::Permissions::from_mode(0o600))?;
                }
            }
            return Ok(parsed);
        }
        Err(io::Error::new(io::ErrorKind::WouldBlock, "state file changed repeatedly during loading").into())
    }

    fn save(&self, state: &PersistedState) -> Result<(), StorageError> {
        self.existing_state()?;
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let serialized = serde_json::to_string_pretty(state)?;
        // Earlier releases reused this slot. Unlink a leftover entry without
        // opening it, so its old contents and permissions cannot be reused.
        match retry_state_contention(|| fs::remove_file(self.path.with_extension("json.tmp"))) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let tmp_path = self.path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut temporary = options.open(&tmp_path)?;
        let result = (|| {
            #[cfg(unix)]
            {
                use std::os::unix::fs::{MetadataExt, PermissionsExt};
                let metadata = temporary.metadata()?;
                if metadata.nlink() != 1 {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "temporary state file is not exclusive"));
                }
                if metadata.permissions().mode() & 0o7777 != 0o600 {
                    temporary.set_permissions(fs::Permissions::from_mode(0o600))?;
                }
            }
            temporary.write_all(serialized.as_bytes())?;
            temporary.sync_all()?;
            drop(temporary);
            // Only a complete private file may replace the last good state.
            retry_state_contention(|| {
                // Recheck the name on every attempt while keeping the first complete
                // temporary file untouched for an atomic replacement.
                match fs::symlink_metadata(&self.path) {
                    Ok(metadata) => check_state_file(&metadata)?,
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error),
                }
                fs::rename(&tmp_path, &self.path)
            })
        })();
        if result.is_err() { let _ = fs::remove_file(&tmp_path); }
        result.map_err(StorageError::Io)
    }
}

#[cfg(windows)]
fn retry_state_contention<T>(mut operation: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    // On Windows, another reader or rename can transiently deny an atomic replacement.
    // Never unlink the destination or fall back to copying when contention persists.
    const DELAYS_MS: [u64; 8] = [1, 2, 4, 8, 16, 32, 64, 64];
    for delay in DELAYS_MS {
        match operation() {
            Err(error) if matches!(error.raw_os_error(), Some(5 | 32 | 33)) => {
                std::thread::sleep(std::time::Duration::from_millis(delay));
            }
            result => return result,
        }
    }
    operation()
}

#[cfg(not(windows))]
fn retry_state_contention<T>(operation: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    operation()
}

fn check_state_file(metadata: &fs::Metadata) -> io::Result<()> {
    if !metadata.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "state path is not a regular file"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.nlink() > 1 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "state file has multiple hard links"));
        }
    }
    Ok(())
}

fn same_state_file(entry: &fs::Metadata, opened: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        opened.nlink() == 1 && entry.dev() == opened.dev() && entry.ino() == opened.ino()
    }
    #[cfg(not(unix))]
    {
        // Windows opens the reparse point itself and retains inherited ACLs.
        entry.is_file() && opened.is_file()
    }
}

fn open_existing_state(path: &Path) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // Darwin's public <sys/fcntl.h> flags, applied at the actual open.
        const O_NOFOLLOW: i32 = 0x100;
        const O_NONBLOCK: i32 = 0x004;
        options.custom_flags(O_NOFOLLOW | O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    options.open(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn linked_state_entries_are_rejected_without_changing_the_fixture_target() {
        use std::os::unix::fs::{symlink, DirBuilderExt, PermissionsExt};
        let dir = std::env::temp_dir().join(format!("dearping-state-links-{}", uuid::Uuid::new_v4()));
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let state = PersistedState::new_default();
        let saved = serde_json::to_vec(&state).unwrap();
        let target = dir.join("separate-fixture.json");
        fs::write(&target, &saved).unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o640)).unwrap();
        let store = JsonFileStore::new(dir.join("state.json"));

        for destination in [&target, &dir.join("missing-fixture.json")] {
            symlink(destination, store.path()).unwrap();
            assert!(store.load().is_err());
            assert!(store.save(&state).is_err());
            assert_eq!(fs::read_link(store.path()).unwrap(), *destination);
            fs::remove_file(store.path()).unwrap();
        }
        assert!(!dir.join("missing-fixture.json").exists());
        fs::hard_link(&target, store.path()).unwrap();
        assert!(store.load().is_err());
        assert!(store.save(&state).is_err());
        assert_eq!(fs::metadata(&target).unwrap().permissions().mode() & 0o777, 0o640);
        assert_eq!(fs::read(&target).unwrap(), saved);
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn credential_state_and_leftover_temporary_files_are_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("dearping-private-state-{}", uuid::Uuid::new_v4()));
        let store = JsonFileStore::new(dir.join("state.json"));
        let state = PersistedState::new_default();
        store.save(&state).unwrap();
        assert_eq!(fs::metadata(store.path()).unwrap().permissions().mode() & 0o777, 0o600);

        // Old releases created both files according to the process umask.
        fs::set_permissions(store.path(), fs::Permissions::from_mode(0o644)).unwrap();
        store.load().unwrap();
        assert_eq!(fs::metadata(store.path()).unwrap().permissions().mode() & 0o777, 0o600);
        let temporary = store.path().with_extension("json.tmp");
        fs::write(&temporary, b"stale output").unwrap();
        fs::set_permissions(&temporary, fs::Permissions::from_mode(0o644)).unwrap();
        store.save(&state).unwrap();
        assert_eq!(fs::metadata(store.path()).unwrap().permissions().mode() & 0o777, 0o600);
        assert!(!temporary.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn invalid_state_path_does_not_change_directory_permissions_or_return_a_new_identity() {
        let dir = std::env::temp_dir().join(format!("dearping-invalid-path-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let permissions = fs::metadata(&dir).unwrap().permissions();
        let error = JsonFileStore::new(&dir).load().unwrap_err();
        assert!(matches!(error, StorageError::Io(e) if e.kind() == std::io::ErrorKind::InvalidData));
        assert_eq!(fs::metadata(&dir).unwrap().permissions(), permissions);

        #[cfg(unix)]
        {
            let file = dir.join("regular-file");
            fs::write(&file, b"leave this intact").unwrap();
            assert!(JsonFileStore::new(file.join("state.json")).load().is_err());
            assert_eq!(fs::read(&file).unwrap(), b"leave this intact");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn independent_writers_replace_only_their_own_complete_files() {
        let dir = std::env::temp_dir().join(format!("dearping-writers-{}", uuid::Uuid::new_v4()));
        let path = dir.join("state.json");
        let barrier = std::sync::Barrier::new(4);
        std::thread::scope(|scope| {
            for writer in 0..4 {
                let path = &path;
                let barrier = &barrier;
                scope.spawn(move || {
                    let store = JsonFileStore::new(path);
                    let mut state = PersistedState::new_default();
                    barrier.wait();
                    for revision in 0..25 {
                        state.profile.display_name = format!("writer-{writer}-{revision}");
                        store.save(&state).unwrap();
                        assert!(store.load().unwrap().profile.display_name.starts_with("writer-"));
                    }
                });
            }
        });
        let last = JsonFileStore::new(&path).load().unwrap();
        assert!(last.profile.display_name.ends_with("-24"));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn a_temporarily_busy_state_file_can_be_replaced_without_losing_the_original() {
        use std::os::windows::fs::OpenOptionsExt;
        use std::time::Duration;

        let dir = std::env::temp_dir().join(format!("dearping-busy-{}", uuid::Uuid::new_v4()));
        let store = JsonFileStore::new(dir.join("state.json"));
        let mut state = PersistedState::new_default();
        store.save(&state).unwrap();
        const FILE_SHARE_READ_WRITE: u32 = 0x0000_0003;
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ_WRITE)
            .open(store.path())
            .unwrap();
        let old_name = state.profile.display_name.clone();
        let reader = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            let mut contents = String::new();
            let mut held = held;
            held.read_to_string(&mut contents).unwrap();
            assert_eq!(serde_json::from_str::<PersistedState>(&contents).unwrap().profile.display_name, old_name);
        });
        state.profile.display_name = "Saved after busy reader".into();
        store.save(&state).unwrap();
        reader.join().unwrap();
        assert_eq!(store.load().unwrap().profile.display_name, "Saved after busy reader");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn damaged_state_is_reported_without_overwriting_it_with_defaults() {
        let dir = std::env::temp_dir().join(format!("dearping-damaged-state-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let store = JsonFileStore::new(dir.join("state.json"));
        for damaged in [b"{\"profile\":".as_slice(), b"not json".as_slice(), b"\xff\xfe".as_slice()] {
            fs::write(store.path(), damaged).unwrap();
            #[cfg(unix)]
            fs::set_permissions(store.path(), std::os::unix::fs::PermissionsExt::from_mode(0o640)).unwrap();
            let original_permissions = fs::metadata(store.path()).unwrap().permissions();
            assert!(store.load().is_err());
            assert_eq!(fs::read(store.path()).unwrap(), damaged);
            assert_eq!(fs::metadata(store.path()).unwrap().permissions(), original_permissions);
        }
        fs::remove_dir_all(dir).unwrap();
    }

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
