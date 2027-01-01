//! What the **+** of the Food Tracker and of Cardio fans out. The person chooses
//! the bubbles, on up to [`RUNGS`] rungs of up to [`RING`], as they do for the
//! footer's [quick menus](crate::quick_menu).

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::quick_menu::{RING, RUNGS};

/// What a bubble of one tracker can do.
pub trait Bubble: Clone + PartialEq + Serialize + DeserializeOwned + 'static {
	/// The bubbles until someone chooses otherwise, rung by rung from the button
	/// out.
	fn usual() -> Vec<Vec<Self>>;

	/// Whether several of it are of use. Of anything else there is only one.
	fn repeats(&self) -> bool {
		false
	}
}

/// What a bubble of the Food Tracker's + does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FoodBubble {
	Voice,
	Picture,
	/// A recipe or a meal from before.
	Recipe,
	Manual,
	Upload,
	Search,
	/// A glass of water, at once.
	Water,
	/// A food of one's own, to have later.
	NewFood,
	/// The saved recipes, to change them.
	Recipes,
	Fasting,
}

impl FoodBubble {
	pub const ALL: [Self; 10] = [
		Self::Voice,
		Self::Picture,
		Self::Recipe,
		Self::Manual,
		Self::Upload,
		Self::Search,
		Self::Water,
		Self::NewFood,
		Self::Recipes,
		Self::Fasting,
	];

	/// The word in the bubble.
	pub fn name(self) -> &'static str {
		match self {
			Self::Voice => "Voice",
			Self::Picture => "Picture",
			Self::Recipe => "Add Recipe",
			Self::Manual => "Add manually",
			Self::Upload => "Upload",
			Self::Search => "Search",
			Self::Water => "Glass",
			Self::NewFood => "New food",
			Self::Recipes => "Recipes",
			Self::Fasting => "Fasting",
		}
	}

	/// What it does, which says the name too.
	pub fn label(self) -> &'static str {
		match self {
			Self::Search => "Search foods",
			Self::Water => "Glass of water",
			Self::Fasting => "Fasting timer",
			_ => self.name(),
		}
	}

	/// Whether it adds to the day, and does not open something else.
	pub fn adds(self) -> bool {
		!matches!(self, Self::NewFood | Self::Recipes | Self::Fasting)
	}
}

impl Bubble for FoodBubble {
	fn usual() -> Vec<Vec<Self>> {
		vec![
			vec![Self::Voice, Self::Picture, Self::Recipe, Self::Manual],
			vec![Self::Upload],
		]
	}
}

/// What a bubble of Cardio's + does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardioBubble {
	/// The activity done most lately that has no bubble yet.
	Recent,
	/// Always this one, by its ID.
	Activity(String),
	/// Records, and works out at the end what it was.
	Detect,
	/// Every activity there is.
	More,
	/// A workout that was not recorded.
	Enter,
	/// Routes from files.
	Import,
}

impl Bubble for CardioBubble {
	fn usual() -> Vec<Vec<Self>> {
		vec![
			vec![Self::Recent; RING],
			vec![Self::Detect, Self::More, Self::Enter, Self::Import],
		]
	}

	fn repeats(&self) -> bool {
		*self == Self::Recent
	}
}

/// Where a bubble is: its rung, counted from the button out, and which it is on
/// that from the left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
	pub rung: usize,
	pub bubble: usize,
}

/// A change made to the bubbles in a tracker's settings.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit<T> {
	/// Gives a bubble something else to do. One that did it already takes what
	/// this one did.
	Choose(Place, T),
	/// Puts another at the end of a rung, or on a new one past the last. One that
	/// did the same already moves there.
	Add(usize, T),
	/// Takes one away, and its rung with it if it was the last there.
	Remove(Place),
	/// The usual ones again.
	Reset,
}

/// The bubbles of one menu, rung by rung from the button out. There is always at
/// least one, and no rung is empty.
#[derive(Clone, Debug, PartialEq)]
pub struct Bubbles<T>(Vec<Vec<T>>);

impl<T: Bubble> Default for Bubbles<T> {
	fn default() -> Self {
		Self(T::usual())
	}
}

impl<T: Bubble> Bubbles<T> {
	/// These, without what does not fit and what is there twice.
	pub fn new(rungs: impl IntoIterator<Item = Vec<T>>) -> Self {
		let mut kept: Vec<Vec<T>> = Vec::new();
		for rung in rungs {
			let mut row: Vec<T> = Vec::new();
			for bubble in rung {
				let twice = kept.iter().flatten().chain(&row).any(|it| *it == bubble);
				if row.len() < RING && (bubble.repeats() || !twice) {
					row.push(bubble);
				}
			}
			if !row.is_empty() && kept.len() < RUNGS {
				kept.push(row);
			}
		}
		if kept.is_empty() {
			Self::default()
		} else {
			Self(kept)
		}
	}

	/// Those that still have something to do, or the usual ones if none has.
	pub fn only(&self, has: impl Fn(&T) -> bool) -> Self {
		Self::new(self.0.iter().map(|rung| {
			let bubbles = rung.iter().filter(|bubble| has(bubble));
			bubbles.cloned().collect()
		}))
	}

	pub fn rungs(&self) -> &[Vec<T>] {
		&self.0
	}

	pub fn get(&self, place: Place) -> Option<&T> {
		self.0.get(place.rung)?.get(place.bubble)
	}

	/// Every bubble, with where it is.
	pub fn places(&self) -> impl Iterator<Item = (Place, &T)> {
		self.0.iter().enumerate().flat_map(|(rung, bubbles)| {
			let bubbles = bubbles.iter().enumerate();
			bubbles.map(move |(bubble, what)| (Place { rung, bubble }, what))
		})
	}

	/// The bubble that does this, if there can only be one.
	pub fn place(&self, what: &T) -> Option<Place> {
		let mut places = self.places().filter(|(_, other)| !other.repeats());
		places.find_map(|(place, other)| (other == what).then_some(place))
	}

	/// Whether a rung has room, or there is room for another rung when `rung` is
	/// one past the last.
	pub fn can_add(&self, rung: usize) -> bool {
		match self.0.get(rung) {
			Some(bubbles) => bubbles.len() < RING,
			None => rung == self.0.len() && rung < RUNGS,
		}
	}

	/// One always stays.
	pub fn can_remove(&self) -> bool {
		self.places().nth(1).is_some()
	}

	fn remove(&mut self, place: Place) {
		self.0[place.rung].remove(place.bubble);
		self.0.retain(|rung| !rung.is_empty());
	}

	/// Makes a change, and says which bubble was given something to do.
	pub fn edit(&mut self, edit: Edit<T>) -> Option<Place> {
		match edit {
			Edit::Choose(place, what) => {
				let before = self.get(place)?.clone();
				if let Some(other) = self.place(&what) {
					self.0[other.rung][other.bubble] = before;
				}
				self.0[place.rung][place.bubble] = what;
				Some(place)
			}
			Edit::Add(rung, what) => {
				let before = self.place(&what);
				if !self.can_add(rung) {
					return None;
				}
				if rung == self.0.len() {
					self.0.push(Vec::new());
				}
				self.0[rung].push(what);
				let mut place = Place {
					rung,
					bubble: self.0[rung].len() - 1,
				};
				if let Some(before) = before {
					let rungs = self.0.len();
					self.remove(before);
					if before.rung == place.rung {
						place.bubble -= 1;
					} else if before.rung < place.rung && self.0.len() < rungs {
						place.rung -= 1;
					}
				}
				Some(place)
			}
			Edit::Remove(place) => {
				self.get(place)?;
				if self.can_remove() {
					self.remove(place);
				}
				None
			}
			Edit::Reset => {
				*self = Self::default();
				None
			}
		}
	}
}

impl<T: Serialize> Serialize for Bubbles<T> {
	fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
		self.0.serialize(serializer)
	}
}

impl<'de, T: Bubble> Deserialize<'de> for Bubbles<T> {
	/// Leaves out what this version does not know, which a newer one may have
	/// saved.
	fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
		let rungs = Vec::<Vec<serde_json::Value>>::deserialize(deserializer)?;
		let known = |rung: Vec<serde_json::Value>| {
			let bubbles = rung.into_iter();
			bubbles
				.filter_map(|bubble| serde_json::from_value(bubble).ok())
				.collect()
		};
		Ok(Self::new(rungs.into_iter().map(known)))
	}
}

#[cfg(test)]
mod tests {
	use super::CardioBubble::{Activity, Detect, Enter, Import, More, Recent};
	use super::FoodBubble::{Manual, Picture, Recipe, Upload, Voice, Water};
	use super::*;

	fn at(rung: usize, bubble: usize) -> Place {
		Place { rung, bubble }
	}

	#[test]
	fn the_usual_bubbles_fit_and_none_is_there_twice() {
		let food = Bubbles::<FoodBubble>::default();
		assert_eq!(Bubbles::new(food.rungs().to_vec()), food);
		let cardio = Bubbles::<CardioBubble>::default();
		assert_eq!(Bubbles::new(cardio.rungs().to_vec()), cardio);
	}

	#[test]
	fn choosing_what_another_bubble_does_trades_the_two() {
		let mut food = Bubbles::<FoodBubble>::default();
		assert_eq!(food.edit(Edit::Choose(at(0, 0), Water)), Some(at(0, 0)));
		assert_eq!(food.edit(Edit::Choose(at(0, 1), Upload)), Some(at(0, 1)));
		assert_eq!(
			food.rungs(),
			[vec![Water, Upload, Recipe, Manual], vec![Picture]]
		);
		// Choosing what it does already changes nothing.
		let before = food.clone();
		food.edit(Edit::Choose(at(1, 0), Picture));
		assert_eq!(food, before);
		assert_eq!(food.edit(Edit::Choose(at(2, 0), Voice)), None);
	}

	#[test]
	fn there_can_be_several_recent_activities() {
		let mut cardio = Bubbles::<CardioBubble>::default();
		cardio.edit(Edit::Choose(at(1, 0), Recent));
		assert_eq!(cardio.rungs()[0], vec![Recent; 4]);
		assert_eq!(cardio.rungs()[1], [Recent, More, Enter, Import]);
		cardio.edit(Edit::Add(2, Recent));
		assert_eq!(cardio.rungs()[2], [Recent]);
		assert_eq!(cardio.place(&Recent), None);
	}

	#[test]
	fn a_bubble_is_added_where_there_is_room_and_moves_if_it_was_there() {
		let mut food = Bubbles::<FoodBubble>::default();
		assert!(!food.can_add(0) && food.can_add(1) && food.can_add(2) && !food.can_add(3));
		assert_eq!(food.edit(Edit::Add(0, Water)), None);
		assert_eq!(food.edit(Edit::Add(1, Water)), Some(at(1, 1)));
		// Within its own rung, from another, and from one that is then gone.
		assert_eq!(food.edit(Edit::Add(1, Upload)), Some(at(1, 1)));
		assert_eq!(food.rungs()[1], [Water, Upload]);
		assert_eq!(food.edit(Edit::Add(1, Voice)), Some(at(1, 2)));
		assert_eq!(food.rungs()[0], [Picture, Recipe, Manual]);
		let mut small = Bubbles::new([vec![Voice], vec![Water]]);
		assert_eq!(small.edit(Edit::Add(1, Voice)), Some(at(0, 1)));
		assert_eq!(small.rungs(), [vec![Water, Voice]]);
		assert_eq!(small.edit(Edit::Add(1, Water)), Some(at(1, 0)));
		assert_eq!(small.rungs(), [vec![Voice], vec![Water]]);
	}

	#[test]
	fn the_last_bubble_stays_and_reset_brings_the_usual_ones_back() {
		let mut food = Bubbles::new([vec![Voice], vec![Water]]);
		food.edit(Edit::Remove(at(0, 0)));
		assert_eq!(food.rungs(), [vec![Water]], "its rung went with it");
		assert!(!food.can_remove());
		food.edit(Edit::Remove(at(0, 0)));
		assert_eq!(food.rungs(), [vec![Water]]);
		food.edit(Edit::Reset);
		assert_eq!(food, Bubbles::default());
	}

	#[test]
	fn without_what_is_gone_the_rest_moves_up() {
		let food = Bubbles::new([vec![Water], vec![Voice, Water, Upload]]);
		let dry = food.only(|bubble| *bubble != Water);
		assert_eq!(dry.rungs(), [vec![Voice, Upload]]);
		assert_eq!(
			Bubbles::new([vec![Water]]).only(|_| false),
			Bubbles::default()
		);
	}

	#[test]
	fn bubbles_are_kept_by_name_and_unknown_ones_are_left_out() {
		let mut cardio = Bubbles::<CardioBubble>::default();
		cardio.edit(Edit::Choose(at(0, 0), Activity("rowing".into())));
		let text = serde_json::to_string(&cardio).unwrap();
		assert!(text.starts_with(r#"[[{"activity":"rowing"},"recent""#));
		let read: Bubbles<CardioBubble> = serde_json::from_str(&text).unwrap();
		assert_eq!(read, cardio);

		let read = |text: &str| serde_json::from_str::<Bubbles<CardioBubble>>(text).unwrap();
		let newer = r#"[["teleport"],["detect",{"planet":4},"detect","recent","recent"]]"#;
		assert_eq!(read(newer).rungs(), [vec![Detect, Recent, Recent]]);
		for nothing in ["[]", "[[]]", r#"[["teleport"]]"#] {
			assert_eq!(read(nothing), Bubbles::default(), "{nothing}");
		}
	}
}
