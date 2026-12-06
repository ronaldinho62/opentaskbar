use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

/// A fresh file path in its own temporary folder.
fn temp_file(name: &str) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let dir = std::env::temp_dir().join(format!(
        "otb-sticky-notes-{name}-{}-{stamp}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir.join(FILE_NAME)
}

fn lines(book: &NoteBook, id: u64) -> Vec<&str> {
    book.get(id)
        .map(|note| note.lines.iter().map(String::as_str).collect())
        .unwrap_or_default()
}

#[test]
fn add_trims_and_refuses_empty_or_too_many_notes() {
    let mut book = NoteBook::default();
    assert_eq!(book.add("   "), Err(NoteError::Empty));
    let first = book.add("  milk  ").unwrap();
    assert_eq!(lines(&book, first), ["milk"]);
    for n in 1..MAX_NOTES {
        book.add(&format!("note {n}")).unwrap();
    }
    assert_eq!(book.add("one more"), Err(NoteError::TooManyNotes));
    assert_eq!(book.notes().len(), MAX_NOTES);
}

#[test]
fn set_line_appends_edits_and_deletes_lines() {
    let mut book = NoteBook::default();
    let id = book.add("shopping").unwrap();
    assert_eq!(book.set_line(id, 1, "milk"), Ok(LineEdit::Changed));
    assert_eq!(book.set_line(id, 2, " bread "), Ok(LineEdit::Changed));
    assert_eq!(lines(&book, id), ["shopping", "milk", "bread"]);
    // Editing a line in place.
    assert_eq!(book.set_line(id, 1, "oat milk"), Ok(LineEdit::Changed));
    assert_eq!(book.set_line(id, 1, "oat milk"), Ok(LineEdit::Unchanged));
    // An empty append or a gap changes nothing.
    assert_eq!(book.set_line(id, 3, "  "), Ok(LineEdit::Unchanged));
    assert_eq!(book.set_line(id, 9, "gap"), Ok(LineEdit::Unchanged));
    // Clearing a line deletes it.
    assert_eq!(book.set_line(id, 0, ""), Ok(LineEdit::Changed));
    assert_eq!(lines(&book, id), ["oat milk", "bread"]);
    assert_eq!(book.set_line(99, 0, "x"), Err(NoteError::Missing));
}

#[test]
fn clearing_the_last_line_removes_the_note() {
    let mut book = NoteBook::default();
    let id = book.add("only line").unwrap();
    assert_eq!(book.set_line(id, 0, " "), Ok(LineEdit::NoteRemoved));
    assert!(book.get(id).is_none());
    assert!(book.latest().is_none());
}

#[test]
fn lines_are_capped() {
    let mut book = NoteBook::default();
    let id = book.add("line 0").unwrap();
    for n in 1..MAX_LINES {
        assert_eq!(
            book.set_line(id, n, &format!("line {n}")),
            Ok(LineEdit::Changed)
        );
    }
    assert_eq!(
        book.set_line(id, MAX_LINES, "too many"),
        Err(NoteError::TooManyLines)
    );
}

#[test]
fn an_edited_note_becomes_the_latest() {
    let mut book = NoteBook::default();
    let old = book.add("old").unwrap();
    let new = book.add("new").unwrap();
    assert_eq!(book.latest().map(|note| note.id), Some(new));
    book.set_line(old, 1, "touched").unwrap();
    assert_eq!(book.latest().map(|note| note.id), Some(old));
    assert!(book.remove(old));
    assert!(!book.remove(old));
    assert_eq!(book.latest().map(|note| note.id), Some(new));
}

#[test]
fn json_round_trip_keeps_notes_lines_and_order() {
    let mut book = NoteBook::default();
    let a = book.add("babamın doğum günü").unwrap();
    book.set_line(a, 1, "\"hediye\" al").unwrap();
    book.add("second").unwrap();
    let parsed = NoteBook::from_json(&book.to_json()).expect("round trip");
    assert_eq!(parsed, book);
}

#[test]
fn from_json_rejects_other_files_and_skips_bad_notes() {
    assert_eq!(NoteBook::from_json("nope"), None);
    assert_eq!(NoteBook::from_json(r#"{"notes": {}}"#), None);
    let book = NoteBook::from_json(
        r#"{"notes":[
            {"id":1,"lines":["  a  ","", 5, "b"]},
            {"id":2,"lines":["  "]},
            {"lines":["no id"]},
            {"id":1,"lines":["duplicate id"]}
        ]}"#,
    )
    .expect("valid root");
    assert_eq!(book.notes().len(), 1);
    assert_eq!(lines(&book, 1), ["a", "b"]);
}

#[test]
fn notes_persist_across_restarts() {
    let path = temp_file("persist");
    let mut service = NoteService::with_path(path.clone());
    assert!(service.loaded().is_none(), "nothing read before load");
    service.load();
    let mut panel = NotesPanel::default();
    panel.click(NEW_ID, &mut service);
    panel.commit("shopping", &mut service);
    panel.commit("milk", &mut service);
    panel.click(DONE_ID, &mut service);

    let mut restarted = NoteService::with_path(path.clone());
    restarted.load();
    let book = restarted.loaded().expect("loaded");
    assert_eq!(book.notes().len(), 1);
    assert_eq!(book.notes()[0].lines, ["shopping", "milk"]);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn corrupt_file_is_set_aside_and_notes_start_empty() {
    let path = temp_file("corrupt");
    std::fs::write(&path, "[ not notes").unwrap();
    let mut service = NoteService::with_path(path.clone());
    assert_eq!(service.book(), &NoteBook::default());
    let dir = path.parent().unwrap();
    let kept = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.starts_with("sticky-notes.json.invalid-"))
        .count();
    assert_eq!(kept, 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn panel_adds_edits_and_deletes_notes() {
    let path = temp_file("panel");
    let mut service = NoteService::with_path(path.clone());
    let mut panel = NotesPanel::default();

    // A new note with an empty first line is not created.
    panel.click(NEW_ID, &mut service);
    panel.commit("  ", &mut service);
    assert_eq!(service.book().notes().len(), 0);
    panel.commit("first", &mut service);
    panel.commit("second line", &mut service);
    panel.click(DONE_ID, &mut service);
    panel.click(NEW_ID, &mut service);
    panel.commit("other note", &mut service);
    panel.click(DONE_ID, &mut service);
    assert_eq!(service.book().notes().len(), 2);

    // The list is newest first: row 1 is the first note. Edit its second line.
    panel.click(NOTE_BASE + 1, &mut service);
    panel.click(LINE_BASE + 1, &mut service);
    panel.commit("edited", &mut service);
    let first = service.book().latest().unwrap().clone();
    assert_eq!(first.lines, ["first", "edited"]);

    // Delete the open note.
    panel.click(DELETE_ID, &mut service);
    assert!(service.book().get(first.id).is_none());
    assert_eq!(panel.view, View::List);
    assert_eq!(service.book().notes().len(), 1);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn panel_spec_shows_lines_and_the_field() {
    let path = temp_file("spec");
    let mut service = NoteService::with_path(path.clone());
    let mut panel = NotesPanel::default();
    panel.click(NEW_ID, &mut service);
    panel.commit("a", &mut service);
    panel.commit("b", &mut service);
    let spec = panel.spec(service.book(), true);
    let rows: Vec<&str> = spec
        .blocks
        .iter()
        .filter_map(|block| match block {
            FlyoutBlock::BadgeRow { title, .. } => Some(title.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(rows, ["a", "b"]);
    assert!(
        spec.blocks
            .iter()
            .any(|block| matches!(block, FlyoutBlock::TextInput { id: INPUT_ID, .. }))
    );
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn chip_text_shortens_the_latest_first_line() {
    let mut book = NoteBook::default();
    book.add("short").unwrap();
    assert_eq!(chip_text(Some(&book)), "short");
    book.add("a very long first line that does not fit")
        .unwrap();
    let text = chip_text(Some(&book));
    assert!(text.ends_with('…'));
    assert!(text.chars().count() <= CHIP_TEXT_CHARS);
}
