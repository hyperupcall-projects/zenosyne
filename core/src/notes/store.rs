//! Database metadata, and taking in what a Markdown file's front matter has.
use std::{collections::HashSet, io, path::Path};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use super::{Library, Note, Saved};

/// Gives a note what is stored for it. Tags in its file, which another editor
/// put there, join those stored. Says whether that added any.
fn metadata(db: &Connection, note: &mut Note) -> io::Result<bool> {
	let stored: Option<(String, String, String)> = db
		.query_row(
			"SELECT color,links,tags FROM notes WHERE id=?1",
			[&note.id],
			|row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
		)
		.optional()
		.map_err(io::Error::other)?;
	if let Some((color, links, tags)) = stored {
		note.color = serde_json::from_value(color.into()).map_err(io::Error::other)?;
		note.links = serde_json::from_str(&links).map_err(io::Error::other)?;
		let tags: Vec<String> = serde_json::from_str(&tags).map_err(io::Error::other)?;
		let found = std::mem::take(&mut note.tags);
		// Two devices can each have added one in a spelling of their own.
		note.add_tags(tags);
		return Ok(note.add_tags(found));
	}
	Ok(false)
}

fn insert(db: &Connection, note: &Note, update: bool) -> io::Result<()> {
	let color = note.color.name().to_lowercase();
	let links = serde_json::to_value(&note.links)
		.map_err(io::Error::other)?
		.to_string();
	let tags = serde_json::to_string(&note.tags).map_err(io::Error::other)?;
	let conflict = if update {
		"DO UPDATE SET color=excluded.color,links=excluded.links,tags=excluded.tags
         WHERE notes.color IS NOT excluded.color OR notes.links IS NOT excluded.links
         OR notes.tags IS NOT excluded.tags"
	} else {
		"DO NOTHING"
	};
	db.execute(
		&format!(
			"INSERT INTO notes(id,color,links,tags) VALUES(?1,?2,?3,?4)
        ON CONFLICT(id) {conflict}"
		),
		params![note.id, color, links, tags],
	)
	.map_err(io::Error::other)?;
	Ok(())
}

pub(super) fn read(directory: &Path, db: &mut Connection) -> io::Result<Library> {
	let mut library = Library::read_files(directory)?;
	// Only a note without an ID, with metadata in its file or with a copied ID is
	// written below. Otherwise this takes no write lock, so a reload (on the UI
	// thread, too) never waits for another connection's writes: in WAL mode
	// readers do not block on a writer.
	let writes = {
		let mut ids = HashSet::new();
		library
			.notes
			.iter()
			.any(|note| note.id.trim().is_empty() || note.migrate || !ids.insert(note.id.as_str()))
	};
	let tx = db
		.transaction_with_behavior(if writes {
			TransactionBehavior::Immediate
		} else {
			TransactionBehavior::Deferred
		})
		.map_err(io::Error::other)?;
	let mut seen = HashSet::new();
	let mut migrated = Library::default();
	for note in &mut library.notes {
		let missing_id = note.id.trim().is_empty();
		if missing_id {
			note.id = super::local_id();
		}
		let mut tagged = metadata(&tx, note)?;
		// A copied file becomes a separate note, starting with the original's metadata.
		if !seen.insert(note.id.clone()) {
			note.id = super::local_id();
			note.migrate = true;
			tagged = false;
		}
		// An ID-only file can arrive before its database row during sync.
		// Do not store default metadata, which would be sent as an edit to it.
		if missing_id || note.migrate {
			insert(&tx, note, tagged)?;
		}
		if missing_id || note.migrate || note.cleanup {
			note.cleanup = false;
			note.migrate = false;
			migrated.notes.push(note.clone());
		}
	}
	// Commit the metadata before removing its old copy from the files. A failed
	// file write can be retried; a failed database commit leaves the files intact.
	tx.commit().map_err(io::Error::other)?;
	if !migrated.notes.is_empty() {
		migrated.write_files(directory)?;
	}
	Ok(library)
}

pub(super) fn save(library: &Library, directory: &Path, db: &mut Connection) -> io::Result<Saved> {
	let tx = db
		.transaction_with_behavior(TransactionBehavior::Immediate)
		.map_err(io::Error::other)?;
	for note in &library.notes {
		insert(&tx, note, true)?;
	}
	tx.commit().map_err(io::Error::other)?;
	let saved = library.write_files(directory)?;
	// Only explicit deletions remove metadata. A file temporarily absent during
	// folder sync must not erase another device's connections.
	let tx = db
		.transaction_with_behavior(TransactionBehavior::Immediate)
		.map_err(io::Error::other)?;
	for id in &library.removed_ids {
		tx.execute("DELETE FROM notes WHERE id=?1", [id])
			.map_err(io::Error::other)?;
	}
	tx.commit().map_err(io::Error::other)?;
	Ok(saved)
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::notes::{Link, LinkKind, Pastel};

	fn database() -> Connection {
		let db = Connection::open_in_memory().unwrap();
		db.execute_batch(crate::settings::schema::CREATE_DATA)
			.unwrap();
		db
	}

	#[test]
	fn migration_survives_restart_and_external_rename() {
		let directory = tempfile::tempdir().unwrap();
		let old = directory.path().join("Old.md");
		std::fs::write(&old, "---\ntags: [keep]\ncolor: rose\nlinks:\n  - kind: habit\n    id: h1\n    title: Read\n---\n# Body\n").unwrap();
		let path = directory.path().join("metadata.sqlite3");
		let mut db = Connection::open(&path).unwrap();
		db.execute_batch(crate::settings::schema::CREATE_DATA)
			.unwrap();
		let library = read(directory.path(), &mut db).unwrap();
		let id = library.notes[0].id.clone();
		assert_eq!(library.notes[0].color, Pastel::Rose);
		assert_eq!(library.notes[0].links[0].id, "h1");
		let text = std::fs::read_to_string(&old).unwrap();
		assert!(text.contains(&id));
		assert!(!text.contains("color:"));
		assert!(!text.contains("links:"));
		assert!(!text.contains("tags:"));
		assert_eq!(library.notes[0].tags, ["keep"]);
		assert_eq!(text, format!("---\nid: \"{id}\"\n---\n# Body\n"));
		drop(db);
		std::fs::rename(old, directory.path().join("New.md")).unwrap();
		let mut db = Connection::open(path).unwrap();
		let mut again = read(directory.path(), &mut db).unwrap();
		again.adopt_identities(&library);
		assert_eq!(again.notes[0].id, id);
		assert_eq!(again.notes[0].title, "New");
		assert_eq!(again.notes[0].color, Pastel::Rose);
		assert_eq!(again.notes[0].links, library.notes[0].links);
		assert_eq!(again.notes[0].tags, ["keep"]);
		let stored: i64 = db
			.query_row("SELECT count(*) FROM notes", [], |r| r.get(0))
			.unwrap();
		assert_eq!(stored, 1);
	}

	#[test]
	fn metadata_edits_and_explicit_deletions_persist() {
		let directory = tempfile::tempdir().unwrap();
		let mut db = database();
		let mut library = Library::default();
		let id = library.create(
			"Plan",
			vec![Link {
				kind: LinkKind::Task,
				occurrence: None,
				id: "task".into(),
				title: "Task".into(),
				day: None,
			}],
		);
		let saved = save(&library, directory.path(), &mut db).unwrap();
		library.saved(&saved);
		let changes = db.total_changes();
		save(&library, directory.path(), &mut db).unwrap();
		assert_eq!(
			db.total_changes(),
			changes,
			"unchanged saves must not journal metadata"
		);
		library.edit(&id, |note| {
			note.color = Pastel::Mint;
			note.links.clear();
		});
		library.tag(&id, "Work");
		save(&library, directory.path(), &mut db).unwrap();
		let again = read(directory.path(), &mut db).unwrap();
		assert_eq!(again.note(&id).unwrap().color, Pastel::Mint);
		assert!(again.note(&id).unwrap().links.is_empty());
		assert_eq!(again.note(&id).unwrap().tags, ["Work"]);
		// An absent file is not a metadata deletion.
		std::fs::remove_file(directory.path().join("Plan.md")).unwrap();
		assert!(read(directory.path(), &mut db).unwrap().notes.is_empty());
		assert!(
			db.query_row("SELECT 1 FROM notes WHERE id=?1", [&id], |_| Ok(()))
				.is_ok()
		);
		library.delete(&id);
		save(&library, directory.path(), &mut db).unwrap();
		assert!(
			db.query_row("SELECT 1 FROM notes WHERE id=?1", [&id], |_| Ok(()))
				.optional()
				.unwrap()
				.is_none()
		);
	}

	#[test]
	fn reading_notes_that_have_ids_does_not_wait_for_a_writer() {
		let directory = tempfile::tempdir().unwrap();
		std::fs::write(directory.path().join("Kept.md"), "---\nid: kept\n---\nBody").unwrap();
		let path = directory.path().join("metadata.sqlite3");
		let mut writer = Connection::open(&path).unwrap();
		let mode: String = writer
			.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))
			.unwrap();
		assert_eq!(mode, "wal");
		writer
			.execute_batch(crate::settings::schema::CREATE_DATA)
			.unwrap();
		let mut db = Connection::open(&path).unwrap();
		db.busy_timeout(std::time::Duration::ZERO).unwrap();

		let busy = writer
			.transaction_with_behavior(TransactionBehavior::Immediate)
			.unwrap();
		assert_eq!(read(directory.path(), &mut db).unwrap().notes[0].id, "kept");
		// Giving a note its ID writes, so that still waits its turn.
		std::fs::write(directory.path().join("New.md"), "Body").unwrap();
		assert!(read(directory.path(), &mut db).is_err());
		busy.rollback().unwrap();
		assert_eq!(read(directory.path(), &mut db).unwrap().notes.len(), 2);
	}

	#[test]
	fn file_arriving_before_metadata_does_not_journal_defaults() {
		let directory = tempfile::tempdir().unwrap();
		std::fs::write(
			directory.path().join("Synced.md"),
			"---\nid: synced-note\naliases: [old]\nunused:\n  nested: true\n---\nBody",
		)
		.unwrap();
		let mut db = database();
		let library = read(directory.path(), &mut db).unwrap();
		assert_eq!(library.notes[0].id, "synced-note");
		assert_eq!(
			std::fs::read_to_string(directory.path().join("Synced.md")).unwrap(),
			"---\nid: \"synced-note\"\n---\nBody"
		);
		assert_eq!(
			db.query_row("SELECT count(*) FROM notes", [], |r| r.get::<_, i64>(0))
				.unwrap(),
			0
		);
		db.execute_batch(
			"INSERT INTO notes VALUES('synced-note','rose','[]','[\"Work\",\"work\",\"Home\"]');",
		)
		.unwrap();
		let library = read(directory.path(), &mut db).unwrap();
		assert_eq!(library.notes[0].color, Pastel::Rose);
		assert_eq!(library.notes[0].tags, ["Work", "Home"]);
	}

	#[test]
	fn tags_another_editor_writes_join_those_the_note_has() {
		let directory = tempfile::tempdir().unwrap();
		let mut db = database();
		let mut library = Library::default();
		let id = library.create("Plan", Vec::new());
		library.edit(&id, |note| note.color = Pastel::Mint);
		library.tag(&id, "Work");
		save(&library, directory.path(), &mut db).unwrap();
		let path = directory.path().join("Plan.md");
		for (written, tags) in [
			("tags: [work, trips]", &["Work", "trips"][..]),
			(
				"tags:\n  - \"#Home\"\n  - 'book club'",
				&["Work", "trips", "Home", "book club"],
			),
			(
				"tags: errands, home",
				&["Work", "trips", "Home", "book club", "errands"],
			),
			("tags:", &["Work", "trips", "Home", "book club", "errands"]),
		] {
			std::fs::write(&path, format!("---\nid: {id}\n{written}\n---\nBody")).unwrap();
			let read_now = read(directory.path(), &mut db).unwrap();
			assert_eq!(read_now.notes[0].tags, tags, "{written}");
			assert_eq!(read_now.notes[0].color, Pastel::Mint);
			// Only the database has them from now on.
			let text = std::fs::read_to_string(&path).unwrap();
			assert_eq!(text, format!("---\nid: \"{id}\"\n---\nBody"));
			assert_eq!(read(directory.path(), &mut db).unwrap(), {
				let mut same = read_now.clone();
				same.notes[0].modified_ms =
					read(directory.path(), &mut db).unwrap().notes[0].modified_ms;
				same
			});
		}
	}

	#[test]
	fn failed_database_write_preserves_legacy_file() {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("Legacy.md");
		let original = "---\ncolor: mint\nlinks: []\n---\nBody";
		std::fs::write(&path, original).unwrap();
		let mut db = database();
		db.execute_batch("CREATE TRIGGER refuse_note BEFORE INSERT ON notes BEGIN SELECT RAISE(ABORT,'unavailable'); END;").unwrap();
		assert!(read(directory.path(), &mut db).is_err());
		assert_eq!(std::fs::read_to_string(path).unwrap(), original);
	}

	#[test]
	fn copied_ids_are_separated_without_losing_metadata() {
		let directory = tempfile::tempdir().unwrap();
		let mut db = database();
		let mut library = Library::default();
		let id = library.create("Original", Vec::new());
		library.edit(&id, |note| note.color = Pastel::Sky);
		library.tag(&id, "Trips");
		save(&library, directory.path(), &mut db).unwrap();
		std::fs::copy(
			directory.path().join("Original.md"),
			directory.path().join("Copy.md"),
		)
		.unwrap();
		let again = read(directory.path(), &mut db).unwrap();
		assert_ne!(again.notes[0].id, again.notes[1].id);
		assert!(again.notes.iter().all(|note| note.color == Pastel::Sky));
		assert!(again.notes.iter().all(|note| note.tags == ["Trips"]));
		let mut reread = read(directory.path(), &mut db).unwrap();
		reread.adopt_identities(&again);
		assert_eq!(reread, again);
	}
}
