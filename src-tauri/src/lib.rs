//! CalendarPRO desktop shell.
//!
//! The UI owns the whole data model; Rust only stores one JSON document in the
//! per-user app data directory and reads/writes the files the user picks in a
//! dialog. Nothing here talks to the network.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Emitter, Manager};

// Tray, mini window and start-with-the-system only exist on computers.
#[cfg(desktop)]
mod desktop;

const MAIN_WINDOW: &str = "main";
const VERSION_MARKER: &str = "last-version";

/// Serializes read-modify-write cycles on the data file.
static DATA_LOCK: Mutex<()> = Mutex::new(());

/// Files bigger than this are refused instead of being loaded into memory.
const MAX_READ_BYTES: u64 = 64 * 1024 * 1024;

/// Daily snapshots kept next to the main data file.
const AUTO_BACKUPS: usize = 14;

fn data_file(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|error| format!("no app data directory: {error}"))?;
    fs::create_dir_all(&dir).map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
    Ok(dir.join("calendar-data.json"))
}

fn backup_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|error| format!("no app data directory: {error}"))?
        .join("backups");
    fs::create_dir_all(&dir).map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
    Ok(dir)
}

fn today_number() -> Result<u64, String> {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("system clock is before 1970: {error}"))?
        .as_secs();
    Ok(seconds / 86_400)
}

/// Keeps the newest `keep` `calendar-<day>.json` files and removes the rest.
fn prune_backups(dir: &Path, keep: usize) -> Result<(), String> {
    let mut snapshots: Vec<(u64, PathBuf)> = Vec::new();
    for entry in fs::read_dir(dir).map_err(|error| format!("cannot list {}: {error}", dir.display()))? {
        let path = entry
            .map_err(|error| format!("cannot read backup entry: {error}"))?
            .path();
        let name = match path.file_name().and_then(|name| name.to_str()) {
            Some(name) => name,
            None => continue,
        };
        let day = match name
            .strip_prefix("calendar-")
            .and_then(|rest| rest.strip_suffix(".json"))
            .and_then(|day| day.parse::<u64>().ok())
        {
            Some(day) => day,
            None => continue,
        };
        snapshots.push((day, path));
    }

    snapshots.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, path) in snapshots.into_iter().skip(keep) {
        let _ = fs::remove_file(path);
    }
    Ok(())
}

#[tauri::command]
fn auto_backup(app: AppHandle, contents: String) -> Result<String, String> {
    serde_json::from_str::<serde_json::Value>(&contents)
        .map_err(|error| format!("refusing to back up invalid data: {error}"))?;
    let dir = backup_dir(&app)?;
    let path = dir.join(format!("calendar-{}.json", today_number()?));
    // The first launch of the day captures the previous session's state, so a
    // later launch on the same day must not overwrite it.
    if !path.exists() {
        fs::write(&path, contents)
            .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    }
    prune_backups(&dir, AUTO_BACKUPS)?;
    Ok(path.display().to_string())
}

/// Copies the main file and its `.bak` byte for byte into the backups folder.
fn snapshot_files(data: &Path, dir: &Path, label: &str) -> Result<(), String> {
    for (source, suffix) in [(data.to_path_buf(), ""), (data.with_extension("json.bak"), "-bak")] {
        if source.exists() {
            let target = dir.join(format!("{label}{suffix}.json"));
            fs::copy(&source, &target)
                .map_err(|error| format!("cannot copy to {}: {error}", target.display()))?;
        }
    }
    Ok(())
}

#[tauri::command]
fn snapshot_data(app: AppHandle, reason: String) -> Result<(), String> {
    if reason.is_empty() || !reason.chars().all(|c| c.is_ascii_lowercase() || c == '-') {
        return Err("invalid snapshot reason".to_string());
    }
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("system clock is before 1970: {error}"))?
        .as_secs();
    snapshot_files(&data_file(&app)?, &backup_dir(&app)?, &format!("{reason}-{seconds}"))
}

#[tauri::command]
fn backup_location(app: AppHandle) -> Result<String, String> {
    Ok(backup_dir(&app)?.display().to_string())
}

/// Reads the JSON document, falling back to the previous good copy when the
/// main file is missing or corrupt.
fn read_data_file(path: &Path) -> Result<Option<String>, String> {
    let backup = path.with_extension("json.bak");
    let mut first_error: Option<String> = None;

    for candidate in [path, backup.as_path()] {
        let text = match fs::read_to_string(candidate) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            // A file that exists but cannot be read (locked, no permission) is
            // not replaced by older data: the caller must not save over it.
            Err(error) => return Err(format!("cannot read {}: {error}", candidate.display())),
        };
        if text.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<serde_json::Value>(&text) {
            Ok(_) => return Ok(Some(text)),
            Err(error) => {
                first_error.get_or_insert_with(|| {
                    format!("invalid data in {}: {error}", candidate.display())
                });
            }
        }
    }

    match first_error {
        Some(error) => Err(error),
        None => Ok(None),
    }
}

/// Writes to a temp file first and keeps the previous document as `.bak`, so a
/// crash mid-save cannot leave the app without readable data.
fn write_atomic(path: &Path, contents: &str) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "data path has no parent directory".to_string())?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;

    let temp = path.with_extension("json.tmp");
    {
        let mut file = fs::File::create(&temp)
            .map_err(|error| format!("cannot create {}: {error}", temp.display()))?;
        file.write_all(contents.as_bytes())
            .map_err(|error| format!("cannot write {}: {error}", temp.display()))?;
        file.sync_all()
            .map_err(|error| format!("cannot flush {}: {error}", temp.display()))?;
    }

    if path.exists() {
        let backup = path.with_extension("json.bak");
        let _ = fs::copy(path, backup);
        #[cfg(windows)]
        fs::remove_file(path).map_err(|error| format!("cannot replace {}: {error}", path.display()))?;
    }

    fs::rename(&temp, path).map_err(|error| format!("cannot save {}: {error}", path.display()))
}

#[tauri::command]
fn load_data(app: AppHandle) -> Result<Option<String>, String> {
    read_data_file(&data_file(&app)?)
}

#[tauri::command]
fn save_data(app: AppHandle, contents: String) -> Result<(), String> {
    serde_json::from_str::<serde_json::Value>(&contents)
        .map_err(|error| format!("refusing to save invalid data: {error}"))?;
    write_atomic(&data_file(&app)?, &contents)
}

/// Appends one event to the stored document. Used by the mini calendar, which
/// must not overwrite the whole file with its own (possibly stale) copy.
fn apply_add_event(doc: &mut serde_json::Value, event: serde_json::Value) -> Result<(), String> {
    let events = doc
        .get_mut("events")
        .and_then(|value| value.as_array_mut())
        .ok_or_else(|| "stored data has no events list".to_string())?;
    let id = event.get("id").and_then(|value| value.as_str()).unwrap_or_default();
    if id.is_empty() {
        return Err("event has no id".to_string());
    }
    if events.iter().any(|item| item.get("id").and_then(|value| value.as_str()) == Some(id)) {
        return Ok(());
    }
    events.push(event);
    Ok(())
}

/// Checks or unchecks one occurrence date of an event.
fn apply_toggle_done(doc: &mut serde_json::Value, event_id: &str, date: &str) -> Result<(), String> {
    let events = doc
        .get_mut("events")
        .and_then(|value| value.as_array_mut())
        .ok_or_else(|| "stored data has no events list".to_string())?;
    let event = events
        .iter_mut()
        .find(|item| item.get("id").and_then(|value| value.as_str()) == Some(event_id))
        .ok_or_else(|| "event not found".to_string())?;
    let object = event.as_object_mut().ok_or_else(|| "invalid event".to_string())?;
    let list = object
        .entry("doneDates")
        .or_insert_with(|| serde_json::Value::Array(Vec::new()));
    let array = list.as_array_mut().ok_or_else(|| "invalid doneDates".to_string())?;
    if let Some(position) = array.iter().position(|item| item.as_str() == Some(date)) {
        array.remove(position);
    } else {
        array.push(serde_json::Value::String(date.to_string()));
    }
    Ok(())
}

fn mutate_data(
    app: &AppHandle,
    change: impl FnOnce(&mut serde_json::Value) -> Result<(), String>,
) -> Result<String, String> {
    let _guard = DATA_LOCK.lock().map_err(|_| "data lock poisoned".to_string())?;
    let path = data_file(app)?;
    let text = read_data_file(&path)?.ok_or_else(|| "no data file yet".to_string())?;
    let mut doc: serde_json::Value =
        serde_json::from_str(&text).map_err(|error| format!("invalid stored data: {error}"))?;
    change(&mut doc)?;
    let updated = serde_json::to_string(&doc).map_err(|error| error.to_string())?;
    write_atomic(&path, &updated)?;
    // The main window reloads from this payload so it never overwrites the change.
    let _ = app.emit_to(MAIN_WINDOW, "data-changed", updated.clone());
    Ok(updated)
}

#[tauri::command]
fn mini_add_event(app: AppHandle, event: serde_json::Value) -> Result<String, String> {
    mutate_data(&app, |doc| apply_add_event(doc, event))
}

#[tauri::command]
fn mini_toggle_done(app: AppHandle, event_id: String, date: String) -> Result<String, String> {
    mutate_data(&app, |doc| apply_toggle_done(doc, &event_id, &date))
}

/// Before the first run of a new version, keeps a copy of the data written by
/// the previous one, so an update can never cost the user their information.
fn snapshot_before_upgrade(app: &AppHandle) {
    let Ok(path) = data_file(app) else { return };
    let marker = path.with_file_name(VERSION_MARKER);
    let current = env!("CARGO_PKG_VERSION");
    let previous = fs::read_to_string(&marker).unwrap_or_default();
    if previous.trim() == current {
        return;
    }
    if path.exists() {
        if let Ok(dir) = backup_dir(app) {
            let label = if previous.trim().is_empty() { "previous" } else { previous.trim() };
            let target = dir.join(format!("pre-update-{label}-to-{current}.json"));
            if !target.exists() {
                let _ = fs::copy(&path, target);
            }
        }
    }
    let _ = fs::write(&marker, current);
}

#[tauri::command]
fn data_location(app: AppHandle) -> Result<String, String> {
    Ok(data_file(&app)?.display().to_string())
}

/// Writes a file the user chose in a native save dialog (export).
#[tauri::command]
fn write_text_file(path: PathBuf, contents: String) -> Result<(), String> {
    if path.is_dir() {
        return Err("the selected path is a directory".to_string());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    fs::write(&path, contents).map_err(|error| format!("cannot write {}: {error}", path.display()))
}

/// Reads a backup the user chose in a native open dialog.
#[tauri::command]
fn read_text_file(path: PathBuf) -> Result<String, String> {
    let metadata =
        fs::metadata(&path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    if metadata.len() > MAX_READ_BYTES {
        return Err(format!(
            "{} is larger than the {} MB import limit",
            path.display(),
            MAX_READ_BYTES / (1024 * 1024)
        ));
    }
    fs::read_to_string(&path).map_err(|error| format!("cannot read {}: {error}", path.display()))
}

#[tauri::command]
fn open_main(app: AppHandle) {
    #[cfg(desktop)]
    desktop::show_main(&app);
    #[cfg(not(desktop))]
    let _ = app;
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(desktop)]
    let builder = desktop::register(builder);

    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            snapshot_before_upgrade(app.handle());
            #[cfg(desktop)]
            desktop::setup(app.handle())?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            open_main,
            quit_app,
            load_data,
            save_data,
            data_location,
            write_text_file,
            read_text_file,
            auto_backup,
            backup_location,
            snapshot_data,
            mini_add_event,
            mini_toggle_done
        ])
        .build(tauri::generate_context!())
        .expect("error while building CalendarPRO")
        .run(|_app, _event| {
            #[cfg(desktop)]
            desktop::on_run_event(_app, &_event);
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> PathBuf {
        std::env::temp_dir().join(format!("parrita-calendar-rust-{}", std::process::id()))
    }

    #[test]
    fn round_trips_and_keeps_the_previous_copy() {
        let dir = temp_dir().join("round-trip");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("calendar-data.json");

        write_atomic(&path, r#"{"version":1}"#).unwrap();
        assert_eq!(read_data_file(&path).unwrap().as_deref(), Some(r#"{"version":1}"#));

        write_atomic(&path, r#"{"version":2}"#).unwrap();
        assert_eq!(read_data_file(&path).unwrap().as_deref(), Some(r#"{"version":2}"#));
        assert!(path.with_extension("json.bak").exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn falls_back_to_the_backup_when_the_main_file_is_corrupt() {
        let dir = temp_dir().join("fallback");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("calendar-data.json");

        write_atomic(&path, r#"{"version":1}"#).unwrap();
        write_atomic(&path, r#"{"version":2}"#).unwrap();
        fs::write(&path, "{ not json").unwrap();

        // The last good document before the corrupt one is the .bak copy.
        assert_eq!(read_data_file(&path).unwrap().as_deref(), Some(r#"{"version":1}"#));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn adds_an_event_without_touching_the_rest() {
        let mut doc: serde_json::Value =
            serde_json::from_str(r#"{"events":[{"id":"a"}],"notes":[1],"settings":{"x":1}}"#).unwrap();
        apply_add_event(&mut doc, serde_json::json!({"id":"b"})).unwrap();
        apply_add_event(&mut doc, serde_json::json!({"id":"b"})).unwrap();
        assert_eq!(doc["events"].as_array().unwrap().len(), 2);
        assert_eq!(doc["notes"][0], 1);
        assert_eq!(doc["settings"]["x"], 1);
    }

    #[test]
    fn toggles_done_dates() {
        let mut doc: serde_json::Value = serde_json::from_str(r#"{"events":[{"id":"a"}]}"#).unwrap();
        apply_toggle_done(&mut doc, "a", "2026-11-22").unwrap();
        assert_eq!(doc["events"][0]["doneDates"][0], "2026-11-22");
        apply_toggle_done(&mut doc, "a", "2026-11-22").unwrap();
        assert_eq!(doc["events"][0]["doneDates"].as_array().unwrap().len(), 0);
        assert!(apply_toggle_done(&mut doc, "zzz", "2026-11-22").is_err());
    }

    #[test]
    fn snapshots_even_unreadable_data_byte_for_byte() {
        let dir = temp_dir().join("snapshot");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("calendar-data.json");
        fs::write(&path, "{ broken").unwrap();
        fs::write(path.with_extension("json.bak"), "{}").unwrap();

        snapshot_files(&path, &dir, "pre-import-1").unwrap();

        assert_eq!(fs::read_to_string(dir.join("pre-import-1.json")).unwrap(), "{ broken");
        assert_eq!(fs::read_to_string(dir.join("pre-import-1-bak.json")).unwrap(), "{}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn returns_none_without_any_document() {
        let path = temp_dir().join("missing").join("calendar-data.json");
        assert_eq!(read_data_file(&path).unwrap(), None);
    }

    #[test]
    fn keeps_only_the_newest_automatic_snapshots() {
        let dir = temp_dir().join("backups");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for day in 1..=20 {
            fs::write(dir.join(format!("calendar-{day}.json")), "{}").unwrap();
        }
        fs::write(dir.join("calendar-data.json.bak"), "{}").unwrap();

        prune_backups(&dir, AUTO_BACKUPS).unwrap();

        let remaining = fs::read_dir(&dir).unwrap().count();
        assert_eq!(remaining, AUTO_BACKUPS + 1);
        assert!(!dir.join("calendar-6.json").exists());
        assert!(dir.join("calendar-20.json").exists());
        assert!(dir.join("calendar-data.json.bak").exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
