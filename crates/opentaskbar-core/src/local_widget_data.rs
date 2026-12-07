//! Bounded local records for widgets that own user content.

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

pub const MAX_QUICK_NOTES: usize = 200;
pub const MAX_TODO_TASKS: usize = 500;
pub const MAX_FILE_DROP_ITEMS: usize = 32;
pub const MAX_CLIPBOARD_HISTORY_ITEMS: usize = 50;
pub const MAX_TITLE_CHARS: usize = 160;
pub const MAX_NOTE_BODY_CHARS: usize = 10_000;
pub const MAX_FILE_PATH_CHARS: usize = 32_767;
pub const MAX_CLIPBOARD_TEXT_CHARS: usize = 8_192;
pub const MAX_CLIPBOARD_IMAGE_BASE64_CHARS: usize = 65_536;
pub const MAX_CLIPBOARD_SOURCE_CHARS: usize = 260;
const SCHEMA_VERSION: u32 = 1;
const MAX_DATA_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct QuickNote {
    pub id: u64,
    pub title: String,
    pub body: String,
    pub pinned: bool,
    pub updated_at_unix_ms: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct TodoTask {
    pub id: u64,
    pub title: String,
    pub completed: bool,
    pub created_at_unix_ms: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct QuickNoteDraft {
    pub note_id: Option<u64>,
    pub title: String,
    pub body: String,
    pub updated_at_unix_ms: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct FileDropEntry {
    pub id: u64,
    pub path: String,
    pub added_at_unix_ms: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum ClipboardEntryContent {
    Text(String),
    PngBase64(String),
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct ClipboardHistoryEntry {
    pub id: u64,
    pub content: ClipboardEntryContent,
    pub source_app: Option<String>,
    pub captured_at_unix_ms: u64,
    pub pinned: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(default)]
pub struct LocalWidgetData {
    schema_version: u32,
    next_id: u64,
    notes: Vec<QuickNote>,
    tasks: Vec<TodoTask>,
    quick_note_draft: Option<QuickNoteDraft>,
    file_drop_entries: Vec<FileDropEntry>,
    clipboard_history_entries: Vec<ClipboardHistoryEntry>,
}

impl Default for LocalWidgetData {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            next_id: 1,
            notes: Vec::new(),
            tasks: Vec::new(),
            quick_note_draft: None,
            file_drop_entries: Vec::new(),
            clipboard_history_entries: Vec::new(),
        }
    }
}

impl LocalWidgetData {
    #[must_use]
    pub fn notes(&self) -> &[QuickNote] {
        &self.notes
    }

    #[must_use]
    pub fn tasks(&self) -> &[TodoTask] {
        &self.tasks
    }

    #[must_use]
    pub fn file_drop_entries(&self) -> &[FileDropEntry] {
        &self.file_drop_entries
    }

    #[must_use]
    pub fn clipboard_history_entries(&self) -> &[ClipboardHistoryEntry] {
        &self.clipboard_history_entries
    }

    #[must_use]
    pub fn quick_note_draft(&self) -> Option<&QuickNoteDraft> {
        self.quick_note_draft.as_ref()
    }

    pub fn set_quick_note_draft(&mut self, draft: QuickNoteDraft) -> io::Result<()> {
        if draft.title.chars().count() > MAX_TITLE_CHARS
            || draft.body.chars().count() > MAX_NOTE_BODY_CHARS
        {
            return Err(invalid_input("note draft exceeds the supported length"));
        }
        if draft
            .note_id
            .is_some_and(|id| !self.notes.iter().any(|note| note.id == id))
        {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "draft note not found",
            ));
        }
        self.quick_note_draft = Some(draft);
        Ok(())
    }

    pub fn clear_quick_note_draft(&mut self) {
        self.quick_note_draft = None;
    }

    pub fn add_note(
        &mut self,
        title: String,
        body: String,
        updated_at_unix_ms: u64,
    ) -> io::Result<u64> {
        let title = valid_title(title)?;
        if body.chars().count() > MAX_NOTE_BODY_CHARS {
            return Err(invalid_input("note body exceeds the supported length"));
        }
        if self.notes.len() >= MAX_QUICK_NOTES {
            return Err(invalid_input("the quick note limit has been reached"));
        }
        let id = self.allocate_id()?;
        self.notes.push(QuickNote {
            id,
            title,
            body,
            pinned: false,
            updated_at_unix_ms,
        });
        Ok(id)
    }

    pub fn update_note(
        &mut self,
        id: u64,
        title: String,
        body: String,
        updated_at_unix_ms: u64,
    ) -> io::Result<()> {
        let title = valid_title(title)?;
        if body.chars().count() > MAX_NOTE_BODY_CHARS {
            return Err(invalid_input("note body exceeds the supported length"));
        }
        let Some(note) = self.notes.iter_mut().find(|note| note.id == id) else {
            return Err(io::Error::new(io::ErrorKind::NotFound, "note not found"));
        };
        note.title = title;
        note.body = body;
        note.updated_at_unix_ms = updated_at_unix_ms;
        Ok(())
    }

    pub fn set_note_pinned(&mut self, id: u64, pinned: bool) -> io::Result<()> {
        if !self.notes.iter().any(|note| note.id == id) {
            return Err(io::Error::new(io::ErrorKind::NotFound, "note not found"));
        }
        if pinned {
            for note in &mut self.notes {
                note.pinned = note.id == id;
            }
        } else if let Some(note) = self.notes.iter_mut().find(|note| note.id == id) {
            note.pinned = false;
        }
        Ok(())
    }

    pub fn delete_note(&mut self, id: u64) -> io::Result<()> {
        remove_record(&mut self.notes, id, "note")?;
        if self
            .quick_note_draft
            .as_ref()
            .is_some_and(|draft| draft.note_id == Some(id))
        {
            self.quick_note_draft = None;
        }
        Ok(())
    }

    pub fn add_task(&mut self, title: String, created_at_unix_ms: u64) -> io::Result<u64> {
        let title = valid_title(title)?;
        if self.tasks.len() >= MAX_TODO_TASKS {
            return Err(invalid_input("the todo task limit has been reached"));
        }
        let id = self.allocate_id()?;
        self.tasks.push(TodoTask {
            id,
            title,
            completed: false,
            created_at_unix_ms,
        });
        Ok(id)
    }

    pub fn set_task_completed(&mut self, id: u64, completed: bool) -> io::Result<()> {
        let Some(task) = self.tasks.iter_mut().find(|task| task.id == id) else {
            return Err(io::Error::new(io::ErrorKind::NotFound, "task not found"));
        };
        task.completed = completed;
        Ok(())
    }

    pub fn delete_task(&mut self, id: u64) -> io::Result<()> {
        remove_record(&mut self.tasks, id, "task")
    }

    pub fn add_file_reference(
        &mut self,
        path: String,
        added_at_unix_ms: u64,
        max_items: usize,
    ) -> io::Result<u64> {
        validate_file_path(&path).map_err(invalid_input)?;
        if self
            .file_drop_entries
            .iter()
            .any(|entry| entry.path.eq_ignore_ascii_case(&path))
        {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "file reference already exists",
            ));
        }
        let max_items = max_items.clamp(1, MAX_FILE_DROP_ITEMS);
        if self.file_drop_entries.len() >= max_items {
            return Err(invalid_input("the file drop item limit has been reached"));
        }
        let id = self.allocate_id()?;
        self.file_drop_entries.push(FileDropEntry {
            id,
            path,
            added_at_unix_ms,
        });
        Ok(id)
    }

    pub fn delete_file_reference(&mut self, id: u64) -> io::Result<()> {
        remove_record(&mut self.file_drop_entries, id, "file reference")
    }

    pub fn clear_file_references(&mut self) {
        self.file_drop_entries.clear();
    }

    pub fn add_clipboard_entry(
        &mut self,
        content: ClipboardEntryContent,
        source_app: Option<String>,
        captured_at_unix_ms: u64,
        max_items: usize,
    ) -> io::Result<u64> {
        validate_clipboard_content(&content).map_err(invalid_input)?;
        let source_app = valid_clipboard_source(source_app).map_err(invalid_input)?;
        let max_items = max_items.clamp(1, MAX_CLIPBOARD_HISTORY_ITEMS);
        if let Some(existing) = self
            .clipboard_history_entries
            .iter_mut()
            .find(|entry| entry.content == content)
        {
            existing.source_app = source_app;
            existing.captured_at_unix_ms = captured_at_unix_ms;
            return Ok(existing.id);
        }
        while self.clipboard_history_entries.len() >= max_items {
            let Some(oldest_unpinned) = self
                .clipboard_history_entries
                .iter()
                .enumerate()
                .filter(|(_, entry)| !entry.pinned)
                .min_by_key(|(_, entry)| entry.captured_at_unix_ms)
                .map(|(index, _)| index)
            else {
                return Err(invalid_input(
                    "the clipboard history item limit has been reached",
                ));
            };
            self.clipboard_history_entries.remove(oldest_unpinned);
        }
        let id = self.allocate_id()?;
        self.clipboard_history_entries.push(ClipboardHistoryEntry {
            id,
            content,
            source_app,
            captured_at_unix_ms,
            pinned: false,
        });
        Ok(id)
    }

    pub fn set_clipboard_entry_pinned(&mut self, id: u64, pinned: bool) -> io::Result<()> {
        let Some(entry) = self
            .clipboard_history_entries
            .iter_mut()
            .find(|entry| entry.id == id)
        else {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "clipboard history entry not found",
            ));
        };
        entry.pinned = pinned;
        Ok(())
    }

    pub fn delete_clipboard_entry(&mut self, id: u64) -> io::Result<()> {
        remove_record(
            &mut self.clipboard_history_entries,
            id,
            "clipboard history entry",
        )
    }

    pub fn clear_clipboard_history(&mut self) {
        self.clipboard_history_entries.clear();
    }

    pub fn prune_clipboard_history(&mut self, now_unix_ms: u64, retention_days: u32) {
        let retention_ms = u64::from(retention_days.clamp(1, 30)) * 24 * 60 * 60 * 1_000;
        self.clipboard_history_entries.retain(|entry| {
            entry.pinned || now_unix_ms.saturating_sub(entry.captured_at_unix_ms) <= retention_ms
        });
    }

    fn allocate_id(&mut self) -> io::Result<u64> {
        let id = self.next_id;
        self.next_id = id
            .checked_add(1)
            .ok_or_else(|| invalid_input("local record identifier space is exhausted"))?;
        Ok(id)
    }

    fn validate(&self) -> io::Result<()> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(invalid_data("unsupported local widget data version"));
        }
        if self.notes.len() > MAX_QUICK_NOTES
            || self.tasks.len() > MAX_TODO_TASKS
            || self.file_drop_entries.len() > MAX_FILE_DROP_ITEMS
            || self.clipboard_history_entries.len() > MAX_CLIPBOARD_HISTORY_ITEMS
        {
            return Err(invalid_data("local widget data exceeds record limits"));
        }
        let mut ids = HashSet::with_capacity(
            self.notes.len()
                + self.tasks.len()
                + self.file_drop_entries.len()
                + self.clipboard_history_entries.len(),
        );
        let mut max_id = 0;
        let mut pinned_count = 0;
        for note in &self.notes {
            validate_record_id(note.id, &mut ids, &mut max_id)?;
            validate_title(&note.title).map_err(invalid_data)?;
            if note.body.chars().count() > MAX_NOTE_BODY_CHARS {
                return Err(invalid_data("note body exceeds the supported length"));
            }
            pinned_count += usize::from(note.pinned);
        }
        for task in &self.tasks {
            validate_record_id(task.id, &mut ids, &mut max_id)?;
            validate_title(&task.title).map_err(invalid_data)?;
        }
        for entry in &self.file_drop_entries {
            validate_record_id(entry.id, &mut ids, &mut max_id)?;
            validate_file_path(&entry.path).map_err(invalid_data)?;
        }
        for entry in &self.clipboard_history_entries {
            validate_record_id(entry.id, &mut ids, &mut max_id)?;
            validate_clipboard_content(&entry.content).map_err(invalid_data)?;
            validate_clipboard_source(entry.source_app.as_deref()).map_err(invalid_data)?;
        }
        if let Some(draft) = &self.quick_note_draft {
            if draft.title.chars().count() > MAX_TITLE_CHARS
                || draft.body.chars().count() > MAX_NOTE_BODY_CHARS
            {
                return Err(invalid_data("note draft exceeds the supported length"));
            }
            if draft
                .note_id
                .is_some_and(|id| !self.notes.iter().any(|note| note.id == id))
            {
                return Err(invalid_data("note draft references a missing note"));
            }
        }
        if pinned_count > 1 {
            return Err(invalid_data("local widget data has multiple pinned notes"));
        }
        if self.next_id <= max_id {
            return Err(invalid_data(
                "local widget data has an invalid next identifier",
            ));
        }
        Ok(())
    }
}

pub fn load_local_widget_data() -> io::Result<LocalWidgetData> {
    load_from(&crate::paths::local_widget_data_path())
}

pub fn load_from(path: &Path) -> io::Result<LocalWidgetData> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(LocalWidgetData::default());
        }
        Err(error) => return Err(error),
    };
    let mut bytes = Vec::new();
    Read::by_ref(&mut file)
        .take(MAX_DATA_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_DATA_BYTES {
        return Err(invalid_data(
            "local widget data file exceeds the supported size",
        ));
    }
    let data: LocalWidgetData = serde_json::from_slice(&bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    data.validate()?;
    Ok(data)
}

pub fn save_to(path: &Path, data: &LocalWidgetData) -> io::Result<()> {
    data.validate()?;
    let serialized = serde_json::to_vec_pretty(data)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    if serialized.len() as u64 > MAX_DATA_BYTES {
        return Err(invalid_input(
            "local widget data exceeds the supported size",
        ));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = crate::settings::unique_settings_tmp(path);
    let result = (|| {
        let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        file.write_all(&serialized)?;
        file.sync_all()?;
        drop(file);
        crate::settings::replace_file_with_retry(&tmp, path)
    })();
    if result.is_err() {
        drop(fs::remove_file(&tmp));
    }
    result
}

pub fn save_local_widget_data(data: &LocalWidgetData) -> io::Result<()> {
    save_to(&crate::paths::local_widget_data_path(), data)
}

fn valid_title(title: String) -> io::Result<String> {
    let title = title.trim().to_owned();
    validate_title(&title).map_err(invalid_input)?;
    Ok(title)
}

fn validate_title(title: &str) -> Result<(), &'static str> {
    if title.trim().is_empty() {
        return Err("title cannot be empty");
    }
    if title.chars().count() > MAX_TITLE_CHARS {
        return Err("title exceeds the supported length");
    }
    Ok(())
}

fn validate_file_path(path: &str) -> Result<(), &'static str> {
    if path.is_empty()
        || path.chars().count() > MAX_FILE_PATH_CHARS
        || path.chars().any(char::is_control)
    {
        return Err("file path is empty or exceeds the supported length");
    }
    if !Path::new(path).is_absolute() {
        return Err("file path must be absolute");
    }
    Ok(())
}

fn validate_clipboard_content(content: &ClipboardEntryContent) -> Result<(), &'static str> {
    match content {
        ClipboardEntryContent::Text(text)
            if !text.trim().is_empty()
                && text.chars().count() <= MAX_CLIPBOARD_TEXT_CHARS
                && !text.chars().any(|ch| ch == '\0') =>
        {
            Ok(())
        }
        ClipboardEntryContent::PngBase64(value)
            if value.len() <= MAX_CLIPBOARD_IMAGE_BASE64_CHARS
                && value.starts_with("iVBORw0KGgo")
                && value
                    .bytes()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'+' | b'/' | b'=')) =>
        {
            Ok(())
        }
        _ => Err("clipboard content is empty, unsupported, or exceeds the supported length"),
    }
}

fn valid_clipboard_source(source: Option<String>) -> Result<Option<String>, &'static str> {
    let Some(source) = source else {
        return Ok(None);
    };
    let source = source.trim();
    validate_clipboard_source(Some(source))?;
    if source.is_empty() {
        return Ok(None);
    }
    Ok(Some(source.to_owned()))
}

fn validate_clipboard_source(source: Option<&str>) -> Result<(), &'static str> {
    let Some(source) = source else {
        return Ok(());
    };
    let source = source.trim();
    if source.is_empty() {
        return Ok(());
    }
    if source.chars().count() > MAX_CLIPBOARD_SOURCE_CHARS
        || source.chars().any(char::is_control)
        || source.contains('/')
        || source.contains('\\')
    {
        return Err("clipboard source name is invalid");
    }
    Ok(())
}

fn validate_record_id(id: u64, ids: &mut HashSet<u64>, max_id: &mut u64) -> io::Result<()> {
    if id == 0 || !ids.insert(id) {
        return Err(invalid_data(
            "local widget data has a duplicate or invalid identifier",
        ));
    }
    *max_id = (*max_id).max(id);
    Ok(())
}

fn remove_record<T>(records: &mut Vec<T>, id: u64, kind: &str) -> io::Result<()>
where
    T: HasId,
{
    let Some(index) = records.iter().position(|record| record.id() == id) else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("{kind} not found"),
        ));
    };
    records.remove(index);
    Ok(())
}

trait HasId {
    fn id(&self) -> u64;
}

impl HasId for QuickNote {
    fn id(&self) -> u64 {
        self.id
    }
}

impl HasId for TodoTask {
    fn id(&self) -> u64 {
        self.id
    }
}

impl HasId for FileDropEntry {
    fn id(&self) -> u64 {
        self.id
    }
}

impl HasId for ClipboardHistoryEntry {
    fn id(&self) -> u64 {
        self.id
    }
}

fn invalid_input(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn invalid_data(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
#[path = "../tests/unit/local_widget_data_tests.rs"]
mod tests;
