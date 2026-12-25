//! Habit persistence shared by both clients, independent of their save scheduling.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::Library;
use crate::metrics::store::set_habit_rule;
use crate::task_db::{self, keys};

/// A writable relational habit library with a baseline per editor. Only a
/// successful read enables writes, protecting unreadable data from replacement.
#[derive(Clone, Debug, Default)]
pub struct Storage {
	path: Option<PathBuf>,
	baseline: Arc<Mutex<Library>>,
}
impl PartialEq for Storage {
	fn eq(&self, other: &Self) -> bool {
		self.path == other.path
	}
}

impl Storage {
	pub fn load(path: Option<PathBuf>) -> Result<(Self, Library), String> {
		let path = path.ok_or("There is nowhere to keep habits on this device.")?;
		let storage = Self {
			path: Some(path),
			..Self::default()
		};
		let library = storage.read()?.unwrap_or_default();
		Ok((storage, library))
	}

	/// Reads the current library. A missing path leaves the editor untouched;
	/// an initialized database with no habits returns an empty library.
	///
	/// The habits with a rule come marked by it, as of now.
	pub fn read(&self) -> Result<Option<Library>, String> {
		let Some(path) = self.path() else {
			return Ok(None);
		};
		let result = read(path)?;
		*self.baseline.lock().map_err(|e| e.to_string())? = result.clone().unwrap_or_default();
		Ok(result)
	}

	pub fn path(&self) -> Option<&Path> {
		self.path.as_deref()
	}

	pub fn save(&self, library: &Library) -> Result<(), String> {
		let Some(path) = self.path() else {
			return Ok(());
		};
		let save = || -> Result<(), String> {
			let mut baseline = self.baseline.lock().map_err(|e| e.to_string())?;
			let mut database = task_db::Database::open(path)?;
			let tx = database
				.connection()
				.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
				.map_err(|e| e.to_string())?;
			crate::relational::save_from(
				&tx,
				keys::HABITS,
				&serde_json::to_value(&*baseline).map_err(|e| e.to_string())?,
				&serde_json::to_value(library).map_err(|e| e.to_string())?,
			)
			.map_err(|e| e.to_string())?;
			save_rules(&tx, &baseline, library)?;
			tx.commit().map_err(|e| e.to_string())?;
			*baseline = library.clone();
			Ok(())
		};
		save().map_err(|error| format!("Could not save habits: {error}"))
	}
}

/// The habits kept at `path`, marked by their rules as of now.
pub fn read(path: &Path) -> Result<Option<Library>, String> {
	let mut result: Option<Library> =
		task_db::read_document(path, keys::HABITS).map_err(|error| {
			log::warn!("the saved habits could not be read: {error}");
			"The saved habits could not be read, so changes to habits will not be saved.".to_owned()
		})?;
	if let Some(library) = &mut result {
		let today = crate::clock::now().date_naive();
		// What was marked by hand is still right without the rules.
		if let Err(error) = crate::metrics::habits::apply(path, library, today) {
			log::warn!("the habits' rules could not be worked out: {error}");
		}
	}
	Ok(result)
}

/// Saves the rules that differ from `before`. They are not part of the
/// habits' own tables, which older versions share.
fn save_rules(db: &rusqlite::Connection, before: &Library, after: &Library) -> Result<(), String> {
	for habit in &after.habits {
		let was = before
			.habit(&habit.id)
			.and_then(|habit| habit.rule.as_ref());
		if habit.rule.as_ref() != was {
			set_habit_rule(db, &habit.id, habit.rule.as_ref())?;
		}
	}
	for habit in before.habits.iter().filter(|habit| habit.rule.is_some()) {
		if after.habit(&habit.id).is_none() {
			set_habit_rule(db, &habit.id, None)?;
		}
	}
	Ok(())
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::habits::Habit;

	#[test]
	fn a_missing_document_loads_empty_and_round_trips_the_library() {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("nested/habits.sqlite3");
		let (storage, mut library) = Storage::load(Some(path.clone())).unwrap();
		assert!(library.habits.is_empty());
		assert_eq!(storage.path(), Some(path.as_path()));
		library.habits.push(Habit::new("run", "Run"));
		storage.save(&library).unwrap();
		assert_eq!(Storage::load(Some(path)).unwrap().1, library);
	}

	#[test]
	fn a_rule_is_kept_with_its_habit_and_goes_with_it() {
		use crate::metrics::{Comparison, Rule, Store, Target, habits::HabitRule};
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("habits.sqlite3");
		let rules = || Store::at(&path).habit_rules().unwrap();
		let (storage, mut library) = Storage::load(Some(path.clone())).unwrap();
		let mut habit = Habit::new("water", "Drink water");
		let rule = HabitRule {
			target: Target {
				metric: "food.water".into(),
				rule: Rule::new(Comparison::AtLeast, 2000.0),
				..Target::default()
			},
			since: None,
		};
		habit.rule = Some(rule.clone());
		library.habits.push(habit);
		storage.save(&library).unwrap();
		assert_eq!(rules()["water"], rule);

		let (storage, mut library) = Storage::load(Some(path.clone())).unwrap();
		assert_eq!(library.habits[0].rule, Some(rule.clone()));
		assert!(library.habits[0].measured.is_some());
		// Another device changes it, and an edit elsewhere leaves that alone.
		let mut other = rule.clone();
		other.target.rule.value = 1500.0;
		Store::at(&path)
			.set_habit_rule("water", Some(&other))
			.unwrap();
		library.habits[0].name = "Water".into();
		storage.save(&library).unwrap();
		assert_eq!(rules()["water"], other);

		library.habits[0].rule = None;
		storage.save(&library).unwrap();
		assert!(rules().is_empty());
		library.habits[0].rule = Some(rule);
		storage.save(&library).unwrap();
		library.habits.clear();
		storage.save(&library).unwrap();
		assert!(rules().is_empty(), "nothing is left to mark");
	}

	#[test]
	fn unreadable_documents_never_enable_writes() {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("habits.sqlite3");
		let db = rusqlite::Connection::open(&path).unwrap();
		db.execute_batch("CREATE TABLE documents(key TEXT PRIMARY KEY,value TEXT NOT NULL); INSERT INTO documents VALUES('habits','not json'); PRAGMA user_version=10;").unwrap();
		assert!(Storage::load(Some(path.clone())).is_err());
		let raw: String = rusqlite::Connection::open(&path)
			.unwrap()
			.query_row(
				"SELECT value FROM documents WHERE key=?1",
				[keys::HABITS],
				|row| row.get(0),
			)
			.unwrap();
		assert_eq!(raw, "not json");
		assert!(Storage::load(None).is_err());
		assert!(Storage::default().path().is_none());
		Storage::default().save(&Library::default()).unwrap();
	}

	#[test]
	fn failed_writes_report_an_error_and_can_be_retried() {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("habits.sqlite3");
		let (storage, library) = Storage::load(Some(path.clone())).unwrap();
		std::fs::remove_file(&path).unwrap();
		std::fs::create_dir(&path).unwrap();
		assert!(
			storage
				.save(&library)
				.unwrap_err()
				.starts_with("Could not save habits:")
		);
		std::fs::remove_dir(&path).unwrap();
		storage.save(&library).unwrap();
		assert_eq!(Storage::load(Some(path)).unwrap().1, library);
	}
}
