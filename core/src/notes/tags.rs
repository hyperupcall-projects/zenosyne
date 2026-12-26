//! Tags on notes: short names that group notes, any number to a note.
//!
//! A tag exists only on the notes that have it. Capitals make no difference
//! between two tags, and a note takes a tag in the spelling already in use.

use super::{Library, Note};

/// The longest a tag can be, in characters.
pub const LONGEST: usize = 40;

/// A tag as typed, without its `#` and spare spaces. `None` when nothing is
/// left of it.
pub fn clean(text: &str) -> Option<String> {
	let words: Vec<&str> = text
		.trim()
		.trim_start_matches('#')
		.split(|c: char| c.is_whitespace() || c.is_control())
		.filter(|word| !word.is_empty())
		.collect();
	let tag: String = words.join(" ").chars().take(LONGEST).collect();
	let tag = tag.trim_end();
	(!tag.is_empty()).then(|| tag.to_owned())
}

/// The tags in what was typed or listed, which commas separate.
pub fn typed(text: &str) -> Vec<String> {
	text.split(',').filter_map(clean).collect()
}

pub fn same(a: &str, b: &str) -> bool {
	a.to_lowercase() == b.to_lowercase()
}

/// A tag, and how many notes have it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Count {
	pub name: String,
	pub notes: usize,
}

impl Note {
	pub fn has_tag(&self, tag: &str) -> bool {
		self.tags.iter().any(|own| same(own, tag))
	}

	/// Adds the tags it does not have yet. Says whether there were any.
	pub(super) fn add_tags(&mut self, tags: impl IntoIterator<Item = String>) -> bool {
		let before = self.tags.len();
		for tag in tags {
			if !self.has_tag(&tag) {
				self.tags.push(tag);
			}
		}
		self.tags.len() > before
	}
}

impl Library {
	/// Every tag in use, by name.
	pub fn tags(&self) -> Vec<Count> {
		let mut tags: Vec<Count> = Vec::new();
		for tag in self.notes.iter().flat_map(|note| &note.tags) {
			match tags.iter_mut().find(|count| same(&count.name, tag)) {
				Some(count) => count.notes += 1,
				None => tags.push(Count {
					name: tag.clone(),
					notes: 1,
				}),
			}
		}
		tags.sort_by_key(|count| count.name.to_lowercase());
		tags
	}

	/// Puts the tags in `text` on a note, each once and as other notes
	/// already spell it. Says whether the note changed.
	pub fn tag(&mut self, id: &str, text: &str) -> bool {
		let used = self.tags();
		let mut added = typed(text);
		for tag in &mut added {
			if let Some(known) = used.iter().find(|known| same(&known.name, tag)) {
				*tag = known.name.clone();
			}
		}
		let missing = |note: &Note| added.iter().any(|tag| !note.has_tag(tag));
		if !self.note(id).is_some_and(missing) {
			return false;
		}
		self.edit(id, |note| {
			note.add_tags(added);
		})
	}

	/// Takes a tag off a note. Says whether the note changed.
	pub fn untag(&mut self, id: &str, tag: &str) -> bool {
		self.note(id).is_some_and(|note| note.has_tag(tag))
			&& self.edit(id, |note| note.tags.retain(|own| !same(own, tag)))
	}

	/// The tags to offer for a note while `text` is typed: those it does not
	/// have, the most used first.
	pub fn suggested_tags(&self, id: &str, text: &str) -> Vec<String> {
		let Some(note) = self.note(id) else {
			return Vec::new();
		};
		// The last of several being typed is the one still to finish.
		let last = text.rsplit(',').next().and_then(clean);
		let wanted = last.unwrap_or_default().to_lowercase();
		let mut tags = self.tags();
		tags.retain(|tag| !note.has_tag(&tag.name) && tag.name.to_lowercase().contains(&wanted));
		// Stable, so those used as much stay in order of name.
		tags.sort_by_key(|tag| std::cmp::Reverse(tag.notes));
		tags.into_iter().map(|tag| tag.name).collect()
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn library(notes: &[(&str, &str)]) -> (Library, Vec<String>) {
		let mut library = Library::default();
		let ids = notes
			.iter()
			.map(|(title, tags)| {
				let id = library.create(title, Vec::new());
				library.tag(&id, tags);
				id
			})
			.collect();
		(library, ids)
	}

	#[test]
	fn a_typed_tag_loses_its_hash_and_spare_spaces() {
		assert_eq!(clean("  #Book   club "), Some("Book club".to_owned()));
		assert_eq!(clean(" # "), None);
		assert_eq!(clean(&"é".repeat(60)).unwrap().chars().count(), LONGEST);
		assert_eq!(typed("work, #home,, "), ["work", "home"]);
	}

	#[test]
	fn a_note_has_a_tag_once_in_the_spelling_already_in_use() {
		let (mut library, ids) = library(&[("One", "Work"), ("Two", "work, WORK, trips")]);
		assert_eq!(library.note(&ids[1]).unwrap().tags, ["Work", "trips"]);
		let revision = library.note(&ids[1]).unwrap().revision;
		assert!(!library.tag(&ids[1], "work"));
		assert!(!library.tag(&ids[1], " , "));
		assert_eq!(library.note(&ids[1]).unwrap().revision, revision);

		let count = |name: &str, notes| Count {
			name: name.to_owned(),
			notes,
		};
		assert_eq!(library.tags(), [count("trips", 1), count("Work", 2)]);
		assert!(library.untag(&ids[1], "TRIPS"));
		assert!(!library.untag(&ids[1], "trips"));
		assert_eq!(library.tags(), [count("Work", 2)]);
	}

	#[test]
	fn suggestions_leave_out_what_the_note_has_and_put_the_most_used_first() {
		let (library, ids) = library(&[
			("One", "home, trips"),
			("Two", "trips, work"),
			("Three", "work, trips"),
			("Four", "home"),
		]);
		assert_eq!(library.suggested_tags(&ids[3], ""), ["trips", "work"]);
		assert_eq!(library.suggested_tags(&ids[3], "new, WO"), ["work"]);
		assert!(library.suggested_tags(&ids[3], "garden").is_empty());
	}

	#[test]
	fn search_finds_notes_by_tag_and_a_hash_searches_only_tags() {
		let (mut library, ids) = library(&[("Packing", "Trips"), ("Trips to the dentist", "")]);
		let found = |library: &Library, query: &str| -> Vec<String> {
			let notes = library.search(query);
			let mut ids: Vec<String> = notes.iter().map(|note| note.id.clone()).collect();
			ids.sort();
			ids
		};
		let mut both = ids.clone();
		both.sort();
		assert_eq!(found(&library, "trips"), both);
		assert_eq!(found(&library, "#tri"), [ids[0].clone()]);
		assert!(found(&library, "#pack").is_empty());
		// A heading or a hash in the text is still found as text.
		library.edit(&ids[1], |note| note.body = "Room #12".into());
		assert_eq!(found(&library, "#12"), [ids[1].clone()]);
	}
}
