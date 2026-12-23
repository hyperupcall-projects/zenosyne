//! The history the old format kept: every save of a document with the whole
//! document before and after, and snapshots standing in for the oldest. Read
//! once, to find what it adds up to; nothing writes it any more.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

use crate::database_sync::tree::{self, Nodes, Path};

/// Edits that supply a value only where there is no history at all.
const SEED_ID_PREFIX: &str = "0-seed-";

/// One save of a shared document, or a snapshot standing in for many.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Edit {
	pub id: String,
	pub document: String,
	pub before: Option<String>,
	pub after: Option<String>,
	pub clock: i64,
	/// This edit is a snapshot: `after` is the whole document as of the edits
	/// and snapshots in `folds`, which it replaces.
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	pub snapshot: bool,
	/// For a snapshot, the IDs it replaces.
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub folds: Vec<String>,
}

impl Edit {
	fn order(&self) -> (i64, &str) {
		(self.clock, &self.id)
	}
}

/// How one document's edits are read: the snapshot it starts from, and the
/// IDs that snapshot already accounts for.
struct Lineage<'a> {
	primary: Option<&'a Edit>,
	/// Everything the primary snapshot replaced, directly or through the
	/// snapshots it replaced. Copies of these still around are stale.
	covered: BTreeSet<&'a str>,
}

/// Works out a document's [`Lineage`] from its snapshots.
///
/// A head is a snapshot no other present snapshot folds. Normally there is one.
/// Two devices compacting at the same moment can leave two; the latest by
/// `(clock, id)` is the primary, and the others are ignored. What only a
/// losing snapshot folded is then not covered, so those edits, which were kept
/// for an hour for this reason, replay as ordinary edits and nothing is lost.
fn lineage<'a>(snapshots: &[&'a Edit]) -> Lineage<'a> {
	let folded: BTreeSet<&str> = snapshots
		.iter()
		.flat_map(|s| s.folds.iter().map(String::as_str))
		.collect();
	let primary = snapshots
		.iter()
		.filter(|s| !folded.contains(s.id.as_str()))
		.max_by(|a, b| a.order().cmp(&b.order()))
		.copied();
	let mut covered = BTreeSet::new();
	let mut frontier: Vec<&Edit> = primary.into_iter().collect();
	while let Some(snapshot) = frontier.pop() {
		for id in &snapshot.folds {
			if covered.insert(id.as_str())
				&& let Some(inner) = snapshots.iter().find(|s| s.id == *id)
			{
				frontier.push(inner);
			}
		}
	}
	Lineage { primary, covered }
}

/// The order edits are replayed in, and whether each is read whole.
///
/// Without snapshots this is every edit by `(clock, id)`. With them, each
/// document starts from its primary snapshot (see [`lineage`]) read as the
/// whole document, followed by every edit it does not cover by `(clock, id)`.
/// That includes an edit made offline before the snapshot that the snapshot
/// never saw: it is applied on top rather than lost under it.
fn replay(edits: &[Edit]) -> Vec<(&Edit, bool)> {
	let mut by_document = BTreeMap::<&str, (Vec<&Edit>, Vec<&Edit>)>::new();
	for edit in edits {
		let (snapshots, rest) = by_document.entry(edit.document.as_str()).or_default();
		if edit.snapshot {
			snapshots.push(edit);
		} else {
			rest.push(edit);
		}
	}
	let mut order = Vec::new();
	for (_, (snapshots, mut rest)) in by_document {
		let lineage = lineage(&snapshots);
		rest.retain(|edit| !lineage.covered.contains(edit.id.as_str()));
		rest.sort_by(|a, b| a.order().cmp(&b.order()));
		order.extend(lineage.primary.map(|primary| (primary, true)));
		order.extend(rest.into_iter().map(|edit| (edit, false)));
	}
	order
}

/// What each document's history adds up to, `None` once deleted. JSON that
/// does not parse is an error, never an empty document.
pub(super) fn project(
	edits: &[Edit],
) -> Result<BTreeMap<String, Option<String>>, serde_json::Error> {
	let mut documents = BTreeMap::<String, Nodes>::new();
	for (edit, whole) in replay(edits) {
		// A seed supplies a value only before any history, including a
		// snapshot of a deletion.
		if !whole && edit.id.starts_with(SEED_ID_PREFIX) && documents.contains_key(&edit.document) {
			continue;
		}
		// The snapshot a document starts from is the whole document.
		let before = tree::pieces(edit.before.as_deref().filter(|_| !whole))?;
		let after = tree::pieces(edit.after.as_deref())?;
		tree::apply(
			documents.entry(edit.document.clone()).or_default(),
			&before,
			&after,
		);
	}
	Ok(documents
		.into_iter()
		.map(|(document, nodes)| {
			let value = tree::expand(&Path::new(), &nodes);
			(document, value.map(|value| value.to_string()))
		})
		.collect())
}

#[cfg(test)]
mod tests {
	use super::*;
	use serde_json::{Value, json};

	fn edit(id: &str, clock: i64, before: Option<&Value>, after: Option<&Value>) -> Edit {
		Edit {
			id: id.into(),
			clock,
			document: "habits".into(),
			before: before.map(Value::to_string),
			after: after.map(Value::to_string),
			..Default::default()
		}
	}

	fn value(edits: &[Edit]) -> Value {
		serde_json::from_str(project(edits).unwrap()["habits"].as_ref().unwrap()).unwrap()
	}

	#[test]
	fn concurrent_edits_merge_and_a_snapshot_replaces_only_what_it_folds() {
		let base = json!({"items": [{"id": "a", "n": 0}, {"id": "b", "n": 0}]});
		let mut a = base.clone();
		a["items"][0]["n"] = json!(1);
		let mut b = base.clone();
		b["items"][1]["n"] = json!(2);
		let mut edits = vec![
			edit("seed", 1, None, Some(&base)),
			edit("a", 2, Some(&base), Some(&a)),
			edit("b", 2, Some(&base), Some(&b)),
		];
		let both = json!({"items": [{"id": "a", "n": 1}, {"id": "b", "n": 2}]});
		assert_eq!(value(&edits), both);
		// The snapshot never saw `b`, which is applied on top of it.
		edits.push(Edit {
			snapshot: true,
			folds: vec!["seed".into(), "a".into()],
			..edit("snapshot-1", 2, None, Some(&a))
		});
		assert_eq!(value(&edits), both);
		edits.retain(|edit| edit.snapshot || edit.id == "b");
		assert_eq!(value(&edits), both);
	}

	#[test]
	fn a_losing_concurrent_snapshot_loses_nothing() {
		let base = json!({"a": 0, "b": 0});
		let (a, b) = (json!({"a": 1, "b": 0}), json!({"a": 0, "b": 1}));
		let snapshot = |id: &str, clock, folds: [&str; 2], after| Edit {
			snapshot: true,
			folds: folds.map(str::to_owned).to_vec(),
			..edit(id, clock, None, Some(after))
		};
		let mut edits = vec![
			edit("seed", 1, None, Some(&base)),
			edit("a1", 10, Some(&base), Some(&a)),
			edit("b1", 11, Some(&base), Some(&b)),
			snapshot("snap-a", 10, ["seed", "a1"], &a),
			snapshot("snap-b", 11, ["seed", "b1"], &b),
		];
		assert_eq!(value(&edits), json!({"a": 1, "b": 1}));
		edits.reverse();
		assert_eq!(value(&edits), json!({"a": 1, "b": 1}));
	}

	#[test]
	fn deletions_seeds_and_damage_read_as_they_did() {
		let first = json!({"a": null, "b": []});
		let mut edits = vec![
			edit("s", 1, None, Some(&first)),
			edit("d", 2, Some(&first), None),
		];
		assert_eq!(project(&edits).unwrap()["habits"], None);
		edits.push(edit("0-seed-x", 1, None, Some(&json!({"late": true}))));
		assert_eq!(project(&edits).unwrap()["habits"], None);
		edits.push(edit("r", 3, None, Some(&first)));
		assert_eq!(value(&edits), first);
		edits[0].after = Some("not json".into());
		assert!(project(&edits).is_err());
	}
}
