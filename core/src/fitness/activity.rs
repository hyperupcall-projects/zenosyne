// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//
// Translated from FitoTrack (see `super`): `WorkoutTypeManager.java` and
// `WorkoutType.java`, without the indoor types.

//! What can be recorded: the outdoor activities, those of the [`compendium`],
//! and the person's own.

use serde::{Deserialize, Serialize};

use super::compendium;

/// What an activity's sensor counts, if anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Counts {
	#[default]
	Nothing,
	Steps,
	/// Turns of the pedals.
	Strokes,
	Repetitions,
}

impl Counts {
	pub const ALL: [Self; 4] = [Self::Nothing, Self::Steps, Self::Strokes, Self::Repetitions];

	pub fn label(self) -> &'static str {
		match self {
			Self::Nothing => "Nothing",
			Self::Steps => "Steps",
			Self::Strokes => "Pedal strokes",
			Self::Repetitions => "Repetitions",
		}
	}
}

/// The picture of an activity. The phone draws them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Picture {
	Running,
	Walking,
	Hiking,
	Cycling,
	Skating,
	Skateboarding,
	Rowing,
	Swimming,
	Skiing,
	Riding,
	Sailing,
	Climbing,
	Golf,
	Dog,
	Strength,
	Stretching,
	Dancing,
	Ball,
	Racket,
	MartialArts,
	Paddling,
	#[default]
	#[serde(other)]
	Other,
}

impl Picture {
	pub const ALL: [Self; 22] = [
		Self::Running,
		Self::Walking,
		Self::Hiking,
		Self::Cycling,
		Self::Skating,
		Self::Skateboarding,
		Self::Rowing,
		Self::Swimming,
		Self::Skiing,
		Self::Riding,
		Self::Sailing,
		Self::Climbing,
		Self::Golf,
		Self::Dog,
		Self::Strength,
		Self::Stretching,
		Self::Dancing,
		Self::Ball,
		Self::Racket,
		Self::MartialArts,
		Self::Paddling,
		Self::Other,
	];

	pub fn label(self) -> &'static str {
		match self {
			Self::Running => "Running",
			Self::Walking => "Walking",
			Self::Hiking => "Hiking",
			Self::Cycling => "Cycling",
			Self::Skating => "Skating",
			Self::Skateboarding => "Skateboarding",
			Self::Rowing => "Rowing",
			Self::Swimming => "Swimming",
			Self::Skiing => "Skiing",
			Self::Riding => "Riding",
			Self::Sailing => "Sailing",
			Self::Climbing => "Climbing",
			Self::Golf => "Golf",
			Self::Dog => "Dog walk",
			Self::Strength => "Strength",
			Self::Stretching => "Stretching",
			Self::Dancing => "Dancing",
			Self::Ball => "Ball game",
			Self::Racket => "Racket",
			Self::MartialArts => "Martial arts",
			Self::Paddling => "Paddling",
			Self::Other => "Other",
		}
	}
}

/// A kind of workout.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Activity {
	pub id: String,
	pub name: String,
	/// How far to move before another point of the route is kept, in meters.
	pub min_distance: f64,
	/// `#rrggbb`.
	pub color: String,
	pub picture: Picture,
	/// How hard it is, as a multiple of resting. 0 when nobody knows.
	pub met: f64,
	pub counts: Counts,
}

pub const RUNNING: &str = "running";
pub const WALKING: &str = "walking";
pub const HIKING: &str = "hiking";
pub const CYCLING: &str = "cycling";
pub const INLINE_SKATING: &str = "inline_skating";
pub const SKATEBOARDING: &str = "skateboarding";
pub const ROWING: &str = "rowing";
pub const SWIMMING: &str = "swimming";
pub const OTHER: &str = "other";
/// Worked out from the route once it is over.
pub const AUTO: &str = "auto";

const BUILT_IN: [(&str, &str, f64, &str, Picture, f64, Counts); 10] = [
	(
		RUNNING,
		"Running",
		5.0,
		"#43a047",
		Picture::Running,
		-1.0,
		Counts::Steps,
	),
	(
		WALKING,
		"Walking",
		5.0,
		"#43a047",
		Picture::Walking,
		-1.0,
		Counts::Steps,
	),
	(
		HIKING,
		"Hiking",
		5.0,
		"#009688",
		Picture::Hiking,
		-1.0,
		Counts::Steps,
	),
	(
		CYCLING,
		"Cycling",
		10.0,
		"#a0673f",
		Picture::Cycling,
		-1.0,
		Counts::Strokes,
	),
	(
		INLINE_SKATING,
		"Inline skating",
		7.0,
		"#b8a800",
		Picture::Skating,
		-1.0,
		Counts::Nothing,
	),
	(
		SKATEBOARDING,
		"Skateboarding",
		7.0,
		"#b8a800",
		Picture::Skateboarding,
		-1.0,
		Counts::Nothing,
	),
	(
		ROWING,
		"Rowing",
		7.0,
		"#0078b8",
		Picture::Rowing,
		-1.0,
		Counts::Nothing,
	),
	(
		SWIMMING,
		"Swimming",
		4.0,
		"#0078b8",
		Picture::Swimming,
		8.0,
		Counts::Nothing,
	),
	(
		OTHER,
		"Other",
		7.0,
		"#fb8c00",
		Picture::Other,
		0.0,
		Counts::Repetitions,
	),
	(
		AUTO,
		"Detect on its own",
		5.0,
		"#fb8c00",
		Picture::Other,
		0.0,
		Counts::Steps,
	),
];

impl Activity {
	/// Whether it comes with the app.
	pub fn is_built_in(&self) -> bool {
		BUILT_IN.iter().any(|(id, ..)| *id == self.id)
	}

	/// An empty one, for the person to fill in.
	pub fn blank() -> Self {
		Self {
			id: super::new_id(),
			min_distance: 7.0,
			color: "#fb8c00".into(),
			met: 5.0,
			..Self::default()
		}
	}
}

/// The activities to choose from.
#[derive(Debug, Clone, PartialEq)]
pub struct Activities(Vec<Activity>);

impl Default for Activities {
	fn default() -> Self {
		Self::with([])
	}
}

impl Activities {
	/// Those that come with the app, then `own`.
	pub fn with(own: impl IntoIterator<Item = Activity>) -> Self {
		let built_in =
			BUILT_IN
				.iter()
				.map(
					|&(id, name, min_distance, color, picture, met, counts)| Activity {
						id: id.into(),
						name: name.into(),
						min_distance,
						color: color.into(),
						picture,
						met,
						counts,
					},
				);
		let mut all: Vec<Activity> = built_in.collect();
		for activity in own {
			if !all.iter().any(|known| known.id == activity.id) {
				all.push(activity);
			}
		}
		Self(all)
	}

	pub fn all(&self) -> &[Activity] {
		&self.0
	}

	/// The person's own.
	pub fn own(&self) -> &[Activity] {
		&self.0[BUILT_IN.len()..]
	}

	/// The activity with the ID `id`, or Other for one that is gone.
	pub fn get(&self, id: &str) -> &Activity {
		let find = |id: &str| self.0.iter().find(|activity| activity.id == id);
		find(id)
			.or_else(|| compendium::activity(id))
			.or_else(|| find(OTHER))
			.unwrap_or(&self.0[0])
	}

	pub fn knows(&self, id: &str) -> bool {
		self.0.iter().any(|activity| activity.id == id) || compendium::activity(id).is_some()
	}

	/// All that are always offered, and those of the compendium that were
	/// done; the ones in `recent` first and in its order.
	pub fn by_use(&self, recent: &[String]) -> Vec<Activity> {
		let mut sorted = self.0.clone();
		sorted.extend(
			recent
				.iter()
				.filter_map(|id| compendium::activity(id))
				.cloned(),
		);
		sorted.sort_by_key(|activity| {
			recent
				.iter()
				.position(|id| *id == activity.id)
				.unwrap_or(usize::MAX)
		});
		sorted
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn an_activity_that_is_gone_reads_as_other() {
		let own = Activity {
			name: "Kayak".into(),
			..Activity::blank()
		};
		let id = own.id.clone();
		let activities = Activities::with([own]);
		assert_eq!(activities.get(&id).name, "Kayak");
		assert_eq!(activities.own().len(), 1);
		assert!(!activities.get(&id).is_built_in());
		assert_eq!(activities.get("treadmill").id, OTHER);
	}

	#[test]
	fn the_ones_used_last_come_first() {
		let sorted = Activities::default().by_use(&[CYCLING.into(), HIKING.into()]);
		let ids: Vec<&str> = sorted.iter().take(3).map(|a| a.id.as_str()).collect();
		assert_eq!(ids, [CYCLING, HIKING, RUNNING]);
		// Tennis is offered once it was played.
		let all = Activities::default().by_use(&[]);
		assert!(!all.iter().any(|activity| activity.name == "Tennis"));
		let sorted = Activities::default().by_use(&[CYCLING.into(), "15675".into()]);
		assert_eq!(sorted[1].name, "Tennis");
	}

	#[test]
	fn a_picture_only_a_newer_build_knows_reads_as_other() {
		let read: Picture = serde_json::from_str("\"surfing\"").unwrap();
		assert_eq!(read, Picture::Other);
	}
}
