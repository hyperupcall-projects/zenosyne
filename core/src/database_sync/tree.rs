//! JSON values taken apart into the pieces that merge on their own, and put
//! back together.
//!
//! An object merges field by field and a list item by item, so two devices
//! that changed different parts of one value both keep their change. Each
//! piece is a [`Node`] at a [`Path`]. This module knows nothing of devices or
//! databases; see [`super::cells`] for which of two values of a piece wins.
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// One step into a value.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Part {
	/// A field of an object.
	Field(String),
	/// An item of a list, by its identity (see [`item_ids`]).
	Item(String),
}

/// Where a piece is. A parent sorts before what is under it, and everything
/// under it sorts together.
pub(crate) type Path = Vec<Part>;

/// One piece of a value.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Node {
	/// There is an object here. Its fields are pieces of their own.
	Object,
	/// There is a list here, with its items in this order. The items are
	/// pieces of their own.
	List(Vec<String>),
	/// A string, number, boolean or null.
	Scalar(Value),
	/// A value of any shape that only ever changes as a whole.
	Whole(Value),
}

pub(crate) type Nodes = BTreeMap<Path, Node>;

/// Fields holding a list with a fixed place for each item, such as one per
/// day of the week. Their items are identified by place: were they told apart
/// by what they hold, two devices changing different days would leave eight.
const BY_PLACE: [&str; 2] = ["days", "limits"];

/// The fields that identify a list item, in order of preference.
const IDENTITY: [&str; 5] = ["drive_id", "id", "started_at", "recorded_at", "date"];

/// What tells an item apart from the others in its list.
fn identity(item: &Value) -> String {
	if let Some(object) = item.as_object() {
		for field in IDENTITY {
			if let Some(value) = object.get(field).filter(|value| !value.is_null()) {
				return format!("{field}:{value}");
			}
		}
	}
	// Items without an ID are told apart by what they hold, so both of two
	// concurrent edits to one are kept. Never guess an identity from a title,
	// nor drop one of two equal items.
	let digest = Sha256::digest(item.to_string().as_bytes());
	let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
	format!("hash:{hex}")
}

/// The identity of each item of a list that is at `path`.
fn item_ids(items: &[Value], path: &Path) -> Vec<String> {
	if matches!(path.last(), Some(Part::Field(name)) if BY_PLACE.contains(&name.as_str())) {
		return (0..items.len()).map(|place| format!("@{place}")).collect();
	}
	let mut seen = BTreeMap::<String, usize>::new();
	items
		.iter()
		.map(|item| {
			let id = identity(item);
			let occurrence = seen.entry(id.clone()).or_default();
			let id = format!("{id}#{occurrence}");
			*occurrence += 1;
			id
		})
		.collect()
}

/// Adds the pieces of `value`, which is at `path`, to `nodes`.
pub(crate) fn flatten(value: &Value, path: Path, nodes: &mut Nodes) {
	match value {
		Value::Object(fields) => {
			for (name, value) in fields {
				let mut child = path.clone();
				child.push(Part::Field(name.clone()));
				flatten(value, child, nodes);
			}
			nodes.insert(path, Node::Object);
		}
		Value::Array(items) => {
			let ids = item_ids(items, &path);
			for (item, id) in items.iter().zip(&ids) {
				let mut child = path.clone();
				child.push(Part::Item(id.clone()));
				flatten(item, child, nodes);
			}
			nodes.insert(path, Node::List(ids));
		}
		_ => {
			nodes.insert(path, Node::Scalar(value.clone()));
		}
	}
}

/// The value at `path`, or `None` when nothing is there. Pieces whose parent
/// is gone are not part of any value.
pub(crate) fn expand(path: &Path, nodes: &Nodes) -> Option<Value> {
	match nodes.get(path)? {
		Node::Scalar(value) | Node::Whole(value) => Some(value.clone()),
		Node::Object => {
			let mut fields = Map::new();
			for child in children(path, nodes) {
				if let Some(Part::Field(name)) = child.last()
					&& let Some(value) = expand(&child, nodes)
				{
					fields.insert(name.clone(), value);
				}
			}
			Some(Value::Object(fields))
		}
		Node::List(order) => {
			let mut items = Vec::new();
			let mut seen = BTreeSet::new();
			let ordered = order.iter().map(|id| {
				let mut child = path.clone();
				child.push(Part::Item(id.clone()));
				child
			});
			// Items another device added, which the winning order does not
			// know, follow those it does.
			for child in ordered.chain(children(path, nodes)) {
				if matches!(child.last(), Some(Part::Item(_)))
					&& seen.insert(child.clone())
					&& let Some(value) = expand(&child, nodes)
				{
					items.push(value);
				}
			}
			Some(Value::Array(items))
		}
	}
}

/// The paths directly under `path`. Only the subtree is walked.
fn children(path: &Path, nodes: &Nodes) -> BTreeSet<Path> {
	nodes
		.range::<Path, _>((std::ops::Bound::Excluded(path), std::ops::Bound::Unbounded))
		.map(|(p, _)| p)
		.take_while(|p| p.starts_with(path))
		.map(|p| p[..path.len() + 1].to_vec())
		.collect()
}

/// Makes the changes between `before` and `after` to `target`.
pub(super) fn apply(target: &mut Nodes, before: &Nodes, after: &Nodes) {
	// Parents come before what is under them, so removing one also removes
	// what another edit added under it and leaves no broken shell.
	for path in before.keys().chain(after.keys()).collect::<BTreeSet<_>>() {
		if before.get(path) == after.get(path) {
			continue;
		}
		match after.get(path) {
			None => target.retain(|p, _| !p.starts_with(path)),
			Some(node) => {
				if matches!(node, Node::Scalar(_) | Node::Whole(_)) {
					target.retain(|p, _| !p.starts_with(path));
				}
				target.insert(path.clone(), node.clone());
			}
		}
	}
}

/// The pieces of a JSON text, none for an absent one.
pub(super) fn pieces(text: Option<&str>) -> Result<Nodes, serde_json::Error> {
	let mut nodes = Nodes::new();
	if let Some(text) = text {
		flatten(&serde_json::from_str(text)?, Path::new(), &mut nodes);
	}
	Ok(nodes)
}

/// `current` with the changes from `before` to `after` made to it. For a save
/// made from a view that may since have changed: what the save did not touch
/// stays as `current` has it.
pub fn rebase(
	current: Option<String>,
	before: Option<String>,
	after: Option<String>,
) -> Result<Option<String>, serde_json::Error> {
	let mut nodes = pieces(current.as_deref())?;
	apply(
		&mut nodes,
		&pieces(before.as_deref())?,
		&pieces(after.as_deref())?,
	);
	Ok(expand(&Path::new(), &nodes).map(|value| value.to_string()))
}

/// A path as text: a JSON list with a string for a field and a list of one
/// string for an item, as in `["value","items",["id:7#0"],"name"]`.
pub(crate) fn path_text(path: &Path) -> String {
	Value::Array(
		path.iter()
			.map(|part| match part {
				Part::Field(name) => Value::from(name.as_str()),
				Part::Item(id) => Value::Array(vec![id.as_str().into()]),
			})
			.collect(),
	)
	.to_string()
}

/// The path [`path_text`] wrote, or `None` for any other text.
pub(crate) fn parse_path(text: &str) -> Option<Path> {
	let Value::Array(parts) = serde_json::from_str(text).ok()? else {
		return None;
	};
	parts
		.into_iter()
		.map(|part| match part {
			Value::String(name) => Some(Part::Field(name)),
			Value::Array(id) => match id.as_slice() {
				[Value::String(id)] => Some(Part::Item(id.clone())),
				_ => None,
			},
			_ => None,
		})
		.collect()
}

/// The field of [`Node::Whole`]'s text that holds the value.
const WHOLE: &str = "=";

impl Node {
	/// The piece as JSON: `{}` for an object, a list of identities for a
	/// list, `{"=":value}` for a value that changes as a whole, and any other
	/// value as itself.
	pub(crate) fn text(&self) -> String {
		match self {
			Self::Object => "{}".to_owned(),
			Self::List(order) => Value::from(order.clone()).to_string(),
			Self::Scalar(value) => value.to_string(),
			Self::Whole(value) => {
				let mut fields = Map::new();
				fields.insert(WHOLE.to_owned(), value.clone());
				Value::Object(fields).to_string()
			}
		}
	}

	/// The piece [`Node::text`] wrote, or `None` for any other text.
	pub(crate) fn parse(text: &str) -> Option<Self> {
		Some(match serde_json::from_str(text).ok()? {
			Value::Object(fields) if fields.is_empty() => Self::Object,
			Value::Object(mut fields) if fields.len() == 1 => Self::Whole(fields.remove(WHOLE)?),
			Value::Object(_) => return None,
			Value::Array(order) => Self::List(
				order
					.into_iter()
					.map(|id| match id {
						Value::String(id) => Some(id),
						_ => None,
					})
					.collect::<Option<_>>()?,
			),
			value => Self::Scalar(value),
		})
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use serde_json::json;

	fn nodes(value: &Value) -> Nodes {
		let mut nodes = Nodes::new();
		flatten(value, Path::new(), &mut nodes);
		nodes
	}

	/// Both edits of `base`, one after the other.
	fn both(base: &Value, first: &Value, second: &Value) -> Value {
		let text = |value: &Value| Some(value.to_string());
		let merged = rebase(text(first), text(base), text(second)).unwrap();
		serde_json::from_str(&merged.unwrap()).unwrap()
	}

	#[test]
	fn items_without_an_id_keep_their_existing_hash() {
		assert_eq!(
			identity(&json!(["calendar", "event"])),
			"hash:910af4185a6651fb5c78c46d320bb5153c35a2c0cbe3b932a013af99fb8707e5"
		);
	}

	#[test]
	fn values_survive_being_taken_apart_and_written_as_text() {
		let value = json!({
			"items": [{"id": 7, "name": "a \"b\" / c", "tags": ["x", "x"]}, {"id": 8}, 5, null],
			"empty": {}, "none": [], "null": null, "days": [[], [{"start": 1}], []],
			"[\"odd\"]": 1.5, "": "é\n\u{1}",
		});
		let pieces = nodes(&value);
		assert_eq!(expand(&Path::new(), &pieces), Some(value));
		for (path, node) in &pieces {
			assert_eq!(parse_path(&path_text(path)).as_ref(), Some(path));
			assert_eq!(Node::parse(&node.text()).as_ref(), Some(node));
		}
		let whole = Node::Whole(json!(["reps", 3]));
		assert_eq!(Node::parse(&whole.text()), Some(whole));
		for damaged in ["", "nope", "{\"a\":1}", "[1]", "{\"a\":1,\"=\":2}"] {
			assert_eq!(Node::parse(damaged), None, "{damaged}");
		}
		for damaged in ["", "{}", "[1]", "[[]]", "[[\"a\",\"b\"]]"] {
			assert_eq!(parse_path(damaged), None, "{damaged}");
		}
	}

	#[test]
	fn edits_to_different_fields_items_and_new_items_all_survive() {
		let base = json!({"items": [{"id": 1, "name": "A", "on": false}, {"id": 2}]});
		let first = json!({"items": [{"id": 1, "name": "B", "on": false}, {"id": 2}, {"id": 3}]});
		let second = json!({"items": [{"id": 4}, {"id": 1, "name": "A", "on": true}]});
		assert_eq!(
			both(&base, &first, &second),
			json!({"items": [{"id": 4}, {"id": 1, "name": "B", "on": true}, {"id": 3}]})
		);
	}

	#[test]
	fn equal_items_and_both_versions_of_an_item_without_an_id_are_kept() {
		let base = json!({"items": []});
		let first = json!({"items": [{"text": "A"}, {"text": "A"}]});
		let second = json!({"items": [{"text": "B"}]});
		let merged = both(&base, &first, &second);
		assert_eq!(merged["items"].as_array().unwrap().len(), 3);
	}

	#[test]
	fn a_list_with_an_item_per_day_keeps_its_length() {
		let base = json!({"limits": [60, 60, 60, null, 60, 90, 90]});
		let mut first = base.clone();
		first["limits"][0] = json!(30);
		let mut second = base.clone();
		second["limits"][1] = json!(45);
		assert_eq!(
			both(&base, &first, &second),
			json!({"limits": [30, 45, 60, null, 60, 90, 90]})
		);
	}

	#[test]
	fn deleting_an_item_also_deletes_what_was_added_to_it() {
		let base = json!({"items": [{"id": 1, "name": "A"}]});
		let first = json!({"items": [{"id": 1, "name": "A", "note": "new"}]});
		assert_eq!(
			both(&base, &first, &json!({"items": []})),
			json!({"items": []})
		);
	}

	#[test]
	fn unknown_fields_survive_and_absent_differs_from_null_and_empty() {
		let base = json!({"future": {"data": 7}, "known": 1, "a": null, "b": []});
		let mut second = base.clone();
		second["known"] = json!(2);
		assert_eq!(both(&base, &base, &second), second);
		let text = Some(base.to_string());
		assert_eq!(rebase(text.clone(), text.clone(), None).unwrap(), None);
		assert_eq!(rebase(None, None, text.clone()).unwrap(), text);
		assert!(rebase(Some("not json".into()), None, None).is_err());
	}
}
