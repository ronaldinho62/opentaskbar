//! Sticky Notes widget: short notes of one or more lines, kept in
//! `%LOCALAPPDATA%\OpenTaskbar\sticky-notes.json`. The chip shows the most
//! recently changed note; its flyout lists, adds, edits and deletes notes.

use std::path::PathBuf;

use opentaskbar_core::i18n as loc;
use serde_json::{Value, json};

use super::local_store::{self, JsonDocument, JsonFile};
use crate::design;
use crate::ui::flyout::{FlyoutBlock, FlyoutSpec};

pub const WIDGET_ID: &str = "stickynotes";
const FILE_NAME: &str = "sticky-notes.json";
const FORMAT_VERSION: u64 = 1;
pub const MAX_NOTES: usize = 50;
pub const MAX_LINES: usize = 20;
/// Characters of the first line the dock chip shows before an ellipsis.
const CHIP_TEXT_CHARS: usize = 22;
/// Segoe Fluent Icons `QuickNote`.
pub const NOTE_GLYPH: u16 = 0xE70B;

/// Flyout click ids.
const NEW_ID: u32 = 1;
const DONE_ID: u32 = 2;
const DELETE_ID: u32 = 3;
/// The line field; its text arrives through [`NotesPanel::commit`].
pub const INPUT_ID: u32 = 4;
/// Note rows of the list are `NOTE_BASE + index`, newest first.
const NOTE_BASE: u32 = 100;
/// Line rows of the open note are `LINE_BASE + index`.
const LINE_BASE: u32 = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub id: u64,
    /// Never empty; each line is trimmed and non-empty.
    pub lines: Vec<String>,
}

/// Why a note was not changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteError {
    Empty,
    TooManyNotes,
    TooManyLines,
    /// The note no longer exists.
    Missing,
}

/// What [`NoteBook::set_line`] did to the note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEdit {
    Changed,
    Unchanged,
    /// Its last line was cleared, so the note is gone.
    NoteRemoved,
}

/// The saved notes, least recently changed first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NoteBook {
    notes: Vec<Note>,
}

impl NoteBook {
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    /// The most recently added or edited note.
    pub fn latest(&self) -> Option<&Note> {
        self.notes.last()
    }

    pub fn get(&self, id: u64) -> Option<&Note> {
        self.notes.iter().find(|note| note.id == id)
    }

    /// Adds a note whose first line is `line`.
    pub fn add(&mut self, line: &str) -> Result<u64, NoteError> {
        let line = line.trim();
        if line.is_empty() {
            return Err(NoteError::Empty);
        }
        if self.notes.len() >= MAX_NOTES {
            return Err(NoteError::TooManyNotes);
        }
        let id = self.notes.iter().map(|note| note.id).max().unwrap_or(0) + 1;
        self.notes.push(Note {
            id,
            lines: vec![line.to_owned()],
        });
        Ok(id)
    }

    /// Replaces line `index` of note `id` with `text`, or appends it when
    /// `index` is one past the last line. Empty text deletes the line. A changed
    /// note becomes the latest.
    pub fn set_line(&mut self, id: u64, index: usize, text: &str) -> Result<LineEdit, NoteError> {
        let position = self
            .notes
            .iter()
            .position(|note| note.id == id)
            .ok_or(NoteError::Missing)?;
        let text = text.trim();
        let lines = &mut self.notes[position].lines;
        let count = lines.len();
        if index < count {
            if lines[index] == text {
                return Ok(LineEdit::Unchanged);
            }
            if text.is_empty() {
                lines.remove(index);
                if lines.is_empty() {
                    self.notes.remove(position);
                    return Ok(LineEdit::NoteRemoved);
                }
            } else {
                text.clone_into(&mut lines[index]);
            }
        } else if text.is_empty() || index != count {
            return Ok(LineEdit::Unchanged);
        } else if count >= MAX_LINES {
            return Err(NoteError::TooManyLines);
        } else {
            lines.push(text.to_owned());
        }
        let note = self.notes.remove(position);
        self.notes.push(note);
        Ok(LineEdit::Changed)
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.notes.len();
        self.notes.retain(|note| note.id != id);
        self.notes.len() != before
    }
}

impl JsonDocument for NoteBook {
    fn to_json(&self) -> String {
        let notes: Vec<Value> = self
            .notes
            .iter()
            .map(|note| json!({ "id": note.id, "lines": note.lines }))
            .collect();
        let root = json!({ "version": FORMAT_VERSION, "notes": notes });
        serde_json::to_string_pretty(&root).unwrap_or_default()
    }

    /// Malformed notes and empty lines are skipped; the order is kept.
    fn from_json(text: &str) -> Option<Self> {
        let root: Value = serde_json::from_str(text).ok()?;
        let mut notes: Vec<Note> = Vec::new();
        for entry in root.get("notes")?.as_array()? {
            let Some(id) = entry.get("id").and_then(Value::as_u64) else {
                continue;
            };
            let lines: Vec<String> = entry
                .get("lines")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .take(MAX_LINES)
                .map(str::to_owned)
                .collect();
            if !lines.is_empty() && notes.iter().all(|note| note.id != id) {
                notes.push(Note { id, lines });
            }
        }
        notes.truncate(MAX_NOTES);
        Some(Self { notes })
    }
}

/// The notes with their file.
#[derive(Debug)]
pub struct NoteService {
    file: JsonFile<NoteBook>,
}

impl Default for NoteService {
    fn default() -> Self {
        Self::with_path(local_store::data_path(FILE_NAME))
    }
}

impl NoteService {
    pub fn with_path(path: PathBuf) -> Self {
        Self {
            file: JsonFile::new(path),
        }
    }

    /// Reads the file once, so the chip can show the notes without touching disk.
    pub fn load(&mut self) {
        self.file.get();
    }

    /// The notes if they were read, for paths that must not do disk I/O.
    pub fn loaded(&self) -> Option<&NoteBook> {
        self.file.loaded()
    }

    pub fn book(&mut self) -> &NoteBook {
        self.file.get()
    }

    /// Changes the notes and saves them; the change stays in memory when saving fails.
    fn change<T>(
        &mut self,
        edit: impl FnOnce(&mut NoteBook) -> Result<T, NoteError>,
    ) -> Result<T, ChangeError> {
        let result = edit(self.file.get()).map_err(ChangeError::Rejected)?;
        self.file.save().map_err(|_| ChangeError::SaveFailed)?;
        Ok(result)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChangeError {
    Rejected(NoteError),
    SaveFailed,
}

impl ChangeError {
    /// What the flyout says about it. An empty first line or a note deleted
    /// meanwhile simply changes nothing.
    fn notice(self) -> Option<PanelNotice> {
        match self {
            Self::Rejected(NoteError::TooManyNotes) => Some(PanelNotice::TooManyNotes),
            Self::Rejected(NoteError::TooManyLines) => Some(PanelNotice::TooManyLines),
            Self::Rejected(NoteError::Empty | NoteError::Missing) => None,
            Self::SaveFailed => Some(PanelNotice::SaveFailed),
        }
    }
}

/// The note under the flyout's buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PanelNotice {
    TooManyNotes,
    TooManyLines,
    SaveFailed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum View {
    #[default]
    List,
    /// A note is open; `note` is `None` until its first line is typed and
    /// `line` is the line being edited (`None` adds a line).
    Edit {
        note: Option<u64>,
        line: Option<usize>,
    },
}

/// Flyout state while it is open.
#[derive(Debug, Default)]
pub struct NotesPanel {
    view: View,
    notice: Option<PanelNotice>,
}

impl NotesPanel {
    pub fn click(&mut self, id: u32, service: &mut NoteService) {
        self.notice = None;
        match (id, self.view) {
            (NEW_ID, _) => {
                self.view = if service.book().notes().len() >= MAX_NOTES {
                    self.notice = Some(PanelNotice::TooManyNotes);
                    View::List
                } else {
                    View::Edit {
                        note: None,
                        line: None,
                    }
                };
            }
            (DONE_ID, _) => self.view = View::List,
            (DELETE_ID, View::Edit { note, .. }) => {
                if let Some(note) = note {
                    self.notice = service
                        .change(|book| Ok(book.remove(note)))
                        .err()
                        .and_then(ChangeError::notice);
                }
                self.view = View::List;
            }
            (row, View::List) if row >= NOTE_BASE => {
                let notes = service.book().notes();
                let index = (row - NOTE_BASE) as usize;
                // Rows are newest first.
                if let Some(note) = notes.iter().rev().nth(index) {
                    self.view = View::Edit {
                        note: Some(note.id),
                        line: None,
                    };
                }
            }
            (row, View::Edit { note, line }) if row >= LINE_BASE => {
                let index = (row - LINE_BASE) as usize;
                // A second click on the line being edited goes back to adding one.
                let line = (line != Some(index)).then_some(index);
                self.view = View::Edit { note, line };
            }
            _ => {}
        }
    }

    /// Takes the text typed into the [`INPUT_ID`] field.
    pub fn commit(&mut self, typed: &str, service: &mut NoteService) {
        let View::Edit { note, line } = self.view else {
            return;
        };
        self.notice = None;
        let Some(note) = note else {
            if typed.trim().is_empty() {
                return;
            }
            match service.change(|book| book.add(typed)) {
                Ok(id) => {
                    self.view = View::Edit {
                        note: Some(id),
                        line: None,
                    }
                }
                Err(error) => self.notice = error.notice(),
            }
            return;
        };
        let lines = service.book().get(note).map_or(0, |n| n.lines.len());
        let index = line.unwrap_or(lines);
        match service.change(|book| book.set_line(note, index, typed)) {
            Ok(LineEdit::NoteRemoved) => self.view = View::List,
            Ok(LineEdit::Changed | LineEdit::Unchanged) => {
                self.view = View::Edit {
                    note: Some(note),
                    line: None,
                }
            }
            Err(error) => self.notice = error.notice(),
        }
    }

    pub fn spec(&self, book: &NoteBook, is_dark: bool) -> FlyoutSpec {
        let pal = design::palette(is_dark);
        let mut blocks = vec![FlyoutBlock::HeroHeader {
            glyph: NOTE_GLYPH,
            glyph_color: pal.warning,
            title: loc::t("WidgetStickyNotes"),
            subtitle: Some(count_text(book.notes().len())),
            right_value: None,
        }];
        match self.view {
            View::List => {
                if book.notes().is_empty() {
                    blocks.push(FlyoutBlock::Note(loc::t("StickyNotesEmpty")));
                }
                for (index, note) in book.notes().iter().rev().enumerate() {
                    let rest = note.lines[1..].join(" · ");
                    blocks.push(FlyoutBlock::GlyphActionRow {
                        id: NOTE_BASE + index as u32,
                        glyph: NOTE_GLYPH,
                        glyph_color: pal.warning,
                        title: note.lines[0].clone(),
                        subtitle: (!rest.is_empty()).then_some(rest),
                        badge: None,
                    });
                }
                blocks.push(FlyoutBlock::Separator);
                blocks.push(FlyoutBlock::ButtonBar(vec![(
                    NEW_ID,
                    loc::t("StickyNoteNew"),
                    true,
                )]));
            }
            View::Edit { note, line } => {
                let lines = note
                    .and_then(|id| book.get(id))
                    .map_or(&[][..], |n| n.lines.as_slice());
                for (index, text) in lines.iter().enumerate() {
                    blocks.push(FlyoutBlock::BadgeRow {
                        id: LINE_BASE + index as u32,
                        code: (index + 1).to_string(),
                        title: text.clone(),
                        active: line == Some(index),
                    });
                }
                let (label, value) = match line.and_then(|index| lines.get(index)) {
                    Some(text) => (loc::t("StickyNoteEditLine"), text.clone()),
                    None if lines.is_empty() => (loc::t("StickyNoteFirstLine"), String::new()),
                    None => (loc::t("StickyNoteAddLine"), String::new()),
                };
                blocks.push(FlyoutBlock::TextInput {
                    id: INPUT_ID,
                    label,
                    value,
                    numeric: false,
                    min: 0.0,
                    max: 0.0,
                });
                blocks.push(FlyoutBlock::Note(loc::t("StickyNoteHint")));
                let mut buttons = vec![(DONE_ID, loc::t("StickyNoteDone"), true)];
                if note.is_some() {
                    buttons.push((DELETE_ID, loc::t("StickyNoteDelete"), false));
                }
                blocks.push(FlyoutBlock::ButtonBar(buttons));
            }
        }
        let notice = self.notice.map(|notice| match notice {
            PanelNotice::TooManyNotes => loc::t_fmt("StickyNotesFull", &[&MAX_NOTES.to_string()]),
            PanelNotice::TooManyLines => {
                loc::t_fmt("StickyNoteLinesFull", &[&MAX_LINES.to_string()])
            }
            PanelNotice::SaveFailed => loc::t("StickyNotesSaveFailed"),
        });
        blocks.extend(notice.map(FlyoutBlock::Note));
        FlyoutSpec {
            atmosphere: None,
            title: String::new(),
            subtitle: None,
            width_dips: 300.0,
            blocks,
        }
    }
}

/// "No notes", "1 note" or "{n} notes".
pub fn count_text(count: usize) -> String {
    match count {
        0 => loc::t("StickyNotesNone"),
        1 => loc::t("StickyNoteCountOne"),
        count => loc::t_fmt("StickyNoteCount", &[&count.to_string()]),
    }
}

/// The chip's first line: the latest note's first line, shortened.
pub fn chip_text(book: Option<&NoteBook>) -> String {
    let Some(line) = book.and_then(NoteBook::latest).map(|note| &note.lines[0]) else {
        return loc::t("WidgetStickyNotes");
    };
    if line.chars().count() <= CHIP_TEXT_CHARS {
        return line.clone();
    }
    let short: String = line.chars().take(CHIP_TEXT_CHARS - 1).collect();
    format!("{}…", short.trim_end())
}

#[cfg(test)]
mod tests;
