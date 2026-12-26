// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//
// Translated from OpenNutriTracker (see `crate::food`):
// `physical_activity_data_source.dart`.

//! What else somebody may have done, beside the activities that are always
//! offered: about a hundred, selected by OpenNutriTracker from the 2024 Adult
//! Compendium of Physical Activities (Herrmann et al.,
//! <https://pubmed.ncbi.nlm.nih.gov/38242596/>). A workout has the number the
//! Compendium gives an activity as its activity's ID.

use std::sync::LazyLock;

use super::activity::{
	Activity, CYCLING, Counts, HIKING, INLINE_SKATING, Picture, RUNNING, SKATEBOARDING, WALKING,
};

/// What an activity is grouped under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
	Running,
	Bicycling,
	Conditioning,
	Dancing,
	Sport,
	Water,
	Winter,
}

impl Kind {
	pub const ALL: [Self; 7] = [
		Self::Conditioning,
		Self::Sport,
		Self::Running,
		Self::Bicycling,
		Self::Dancing,
		Self::Water,
		Self::Winter,
	];

	pub fn label(self) -> &'static str {
		match self {
			Self::Running => "Running",
			Self::Bicycling => "Bicycling",
			Self::Conditioning => "Conditioning",
			Self::Dancing => "Dancing",
			Self::Sport => "Sports",
			Self::Water => "Water activities",
			Self::Winter => "Winter activities",
		}
	}

	fn color(self) -> &'static str {
		match self {
			Self::Running => "#43a047",
			Self::Bicycling => "#a0673f",
			Self::Conditioning => "#e53935",
			Self::Dancing => "#d81b60",
			Self::Sport => "#3949ab",
			Self::Water => "#0078b8",
			Self::Winter => "#0288d1",
		}
	}
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Listed {
	/// Its number in the Compendium.
	pub code: &'static str,
	pub name: &'static str,
	pub description: &'static str,
	/// How hard it is, as a multiple of resting.
	pub met: f64,
	pub kind: Kind,
}

impl Listed {
	/// The ID a workout has for it. One that is always offered keeps the ID it
	/// has there, so that nobody's runs are counted as two activities.
	pub fn id(&self) -> &'static str {
		match self.code {
			"12150" => RUNNING,
			"17160" => WALKING,
			"17080" => HIKING,
			"01015" => CYCLING,
			"15592" => INLINE_SKATING,
			"15580" => SKATEBOARDING,
			code => code,
		}
	}

	/// Whether it is one of those that are always offered.
	pub fn is_built_in(&self) -> bool {
		self.id() != self.code
	}

	fn picture(&self) -> Picture {
		match self.code {
			"02010" => Picture::Cycling,
			"02080" => Picture::Rowing,
			"02120" => Picture::Swimming,
			"02160" | "02165" | "02170" | "15300" | "15670" => Picture::Stretching,
			"15030" | "15500" | "15530" | "15652" | "15660" | "15675" | "15740" => Picture::Racket,
			"15100" | "15110" | "15200" | "15425" | "15430" | "15730" => Picture::MartialArts,
			"15055" | "15090" | "15130" | "15150" | "15160" | "15230" | "15235" | "15310"
			| "15320" | "15350" | "15420" | "15460" | "15465" | "15560" | "15562" | "15610"
			| "15620" | "15710" | "15731" => Picture::Ball,
			"15360" | "15590" | "19030" => Picture::Skating,
			"15370" | "15510" | "15544" => Picture::Riding,
			"15255" => Picture::Golf,
			"15533" => Picture::Climbing,
			"15551" => Picture::Strength,
			"15734" => Picture::Running,
			"15480" | "17010" => Picture::Hiking,
			"17165" => Picture::Dog,
			"17170" => Picture::Walking,
			"18070" | "18100" | "18110" | "18225" => Picture::Paddling,
			"18120" => Picture::Sailing,
			"19252" => Picture::Other,
			_ => match self.kind {
				Kind::Running => Picture::Running,
				Kind::Bicycling => Picture::Cycling,
				Kind::Conditioning => Picture::Strength,
				Kind::Dancing => Picture::Dancing,
				Kind::Sport => Picture::Other,
				Kind::Water => Picture::Swimming,
				Kind::Winter => Picture::Skiing,
			},
		}
	}
}

static ACTIVITIES: LazyLock<Vec<Activity>> = LazyLock::new(|| {
	LISTED
		.iter()
		.filter(|listed| !listed.is_built_in())
		.map(|listed| Activity {
			id: listed.code.into(),
			name: listed.name.into(),
			min_distance: 7.0,
			color: listed.kind.color().into(),
			picture: listed.picture(),
			met: listed.met,
			counts: Counts::Nothing,
		})
		.collect()
});

/// The activity with this ID, unless it is one that is always offered.
pub fn activity(id: &str) -> Option<&'static Activity> {
	ACTIVITIES.iter().find(|activity| activity.id == id)
}

/// The one numbered `code`.
pub fn by_code(code: &str) -> Option<&'static Listed> {
	LISTED.iter().find(|listed| listed.code == code)
}

/// How hard an activity that is always offered is at a usual pace, for when
/// nobody knows how far it went.
pub fn usual_effort(id: &str) -> Option<f64> {
	LISTED
		.iter()
		.find(|listed| listed.is_built_in() && listed.id() == id)
		.map(|listed| listed.met)
}

/// The activities matching every word of `query`, or all of them.
pub fn search(query: &str) -> Vec<&'static Listed> {
	let query = query.to_lowercase();
	LISTED
		.iter()
		.filter(|listed| {
			let text = format!(
				"{} {} {}",
				listed.name,
				listed.description,
				listed.kind.label()
			)
			.to_lowercase();
			query.split_whitespace().all(|word| text.contains(word))
		})
		.collect()
}

const fn listed(
	code: &'static str,
	name: &'static str,
	description: &'static str,
	met: f64,
	kind: Kind,
) -> Listed {
	Listed {
		code,
		name,
		description,
		met,
		kind,
	}
}

pub static LISTED: &[Listed] = &[
	listed("01015", "Bicycling", "general", 7.5, Kind::Bicycling),
	listed(
		"01009",
		"Bicycling, mountain",
		"general",
		8.5,
		Kind::Bicycling,
	),
	listed("01070", "Unicycling", "general", 5.0, Kind::Bicycling),
	listed(
		"02010",
		"Bicycling, stationary",
		"general",
		7.5,
		Kind::Conditioning,
	),
	listed(
		"02020",
		"Calisthenics",
		"vigorous effort (e.g., pushups, sit-ups, pull-ups, jumping jacks, burpees)",
		7.5,
		Kind::Conditioning,
	),
	listed(
		"02030",
		"Calisthenics",
		"light or moderate effort, general (e.g., back exercises)",
		3.5,
		Kind::Conditioning,
	),
	listed(
		"02040",
		"Circuit training",
		"including kettlebells, some aerobic movement with minimal rest, vigorous intensity",
		7.5,
		Kind::Conditioning,
	),
	listed(
		"02050",
		"Resistance training",
		"weight lifting, free weight, nautilus or universal",
		6.0,
		Kind::Conditioning,
	),
	listed(
		"02055",
		"Resistance training",
		"vigorous effort, powerlifting or bodybuilding",
		6.0,
		Kind::Conditioning,
	),
	listed(
		"02068",
		"Rope skipping",
		"general",
		12.3,
		Kind::Conditioning,
	),
	listed(
		"02080",
		"Rowing machine",
		"moderate effort",
		7.0,
		Kind::Conditioning,
	),
	listed(
		"02090",
		"Elliptical trainer",
		"moderate effort",
		5.0,
		Kind::Conditioning,
	),
	listed(
		"02095",
		"Stair-treadmill ergometer",
		"general",
		9.0,
		Kind::Conditioning,
	),
	listed(
		"02120",
		"Water exercise",
		"water aerobics, water calisthenics",
		5.3,
		Kind::Conditioning,
	),
	listed("02160", "Yoga", "general, hatha", 3.0, Kind::Conditioning),
	listed("02165", "Pilates", "general", 3.0, Kind::Conditioning),
	listed(
		"02170",
		"Stretching",
		"mild, general",
		2.3,
		Kind::Conditioning,
	),
	listed(
		"02210",
		"High intensity interval exercise",
		"moderate effort",
		7.0,
		Kind::Conditioning,
	),
	listed(
		"02214",
		"High intensity interval exercise",
		"burpees, mountain climbers, squat jumps, Tabata, vigorous effort",
		11.0,
		Kind::Conditioning,
	),
	listed("03015", "Aerobic", "general", 7.3, Kind::Dancing),
	listed("12020", "Jogging", "general", 7.0, Kind::Running),
	listed("12150", "Running", "general", 8.3, Kind::Running),
	listed(
		"12180",
		"Running",
		"on treadmill, general",
		8.0,
		Kind::Running,
	),
	listed("15010", "Archery", "non-hunting", 4.3, Kind::Sport),
	listed(
		"15030",
		"Badminton",
		"social singles and doubles, general",
		5.5,
		Kind::Sport,
	),
	listed("15055", "Basketball", "general", 6.0, Kind::Sport),
	listed("15080", "Billiards", "general", 2.5, Kind::Sport),
	listed("15090", "Bowling", "general", 3.0, Kind::Sport),
	listed("15100", "Boxing", "in ring, general", 12.8, Kind::Sport),
	listed("15110", "Boxing", "punching bag", 5.5, Kind::Sport),
	listed("15130", "Broomball", "general", 7.0, Kind::Sport),
	listed(
		"15135",
		"Children's games",
		"(e.g., hopscotch, 4-square, dodgeball, playground apparatus, t-ball, tetherball, marbles, arcade games), moderate effort",
		5.8,
		Kind::Sport,
	),
	listed(
		"15138",
		"Cheerleading",
		"gymnastic moves, competitive",
		6.0,
		Kind::Sport,
	),
	listed(
		"15150",
		"Cricket",
		"batting, bowling, fielding",
		4.8,
		Kind::Sport,
	),
	listed("15160", "Croquet", "general", 3.3, Kind::Sport),
	listed("15170", "Curling", "general", 4.0, Kind::Sport),
	listed("15180", "Darts", "wall or lawn", 2.5, Kind::Sport),
	listed("15192", "Auto racing", "open wheel", 8.5, Kind::Sport),
	listed("15200", "Fencing", "general", 6.0, Kind::Sport),
	listed(
		"15230",
		"Football",
		"touch, flag, general",
		8.0,
		Kind::Sport,
	),
	listed(
		"15235",
		"Football or baseball",
		"playing catch",
		2.5,
		Kind::Sport,
	),
	listed("15240", "Frisbee playing", "general", 3.0, Kind::Sport),
	listed("15255", "Golf", "general", 4.8, Kind::Sport),
	listed("15300", "Gymnastics", "general", 3.8, Kind::Sport),
	listed("15310", "Hacky sack", "general", 4.0, Kind::Sport),
	listed("15320", "Handball", "general", 12.0, Kind::Sport),
	listed("15340", "Hang gliding", "general", 3.5, Kind::Sport),
	listed("15350", "Hockey, field", "general", 7.8, Kind::Sport),
	listed("15360", "Ice hockey", "general", 8.0, Kind::Sport),
	listed("15370", "Horseback riding", "general", 5.5, Kind::Sport),
	listed("15420", "Jai alai", "general", 12.0, Kind::Sport),
	listed(
		"15425",
		"Martial arts",
		"different types, slower pace, novice performers, practice",
		5.3,
		Kind::Sport,
	),
	listed(
		"15430",
		"Martial arts",
		"different types, moderate pace (e.g., judo, jujitsu, karate, kick boxing, tae kwan do, tai-bo, Muay Thai boxing)",
		10.3,
		Kind::Sport,
	),
	listed("15440", "Juggling", "general", 4.0, Kind::Sport),
	listed("15460", "Lacrosse", "general", 8.0, Kind::Sport),
	listed(
		"15465",
		"Lawn bowling",
		"bocce ball, outdoor",
		3.3,
		Kind::Sport,
	),
	listed(
		"15470",
		"Moto-cross",
		"off-road motor sports, all-terrain vehicle, general",
		4.0,
		Kind::Sport,
	),
	listed("15480", "Orienteering", "general", 9.0, Kind::Sport),
	listed("15500", "Paddleball", "casual, general", 6.0, Kind::Sport),
	listed("15510", "Polo", "on horseback", 8.0, Kind::Sport),
	listed("15530", "Racquetball", "general", 7.0, Kind::Sport),
	listed(
		"15533",
		"Climbing",
		"rock or mountain climbing",
		8.0,
		Kind::Sport,
	),
	listed(
		"15544",
		"Rodeo sports",
		"general, moderate effort",
		5.5,
		Kind::Sport,
	),
	listed(
		"15551",
		"Rope jumping",
		"moderate pace, 100-120 skips/min, general, 2 foot skip, plain bounce",
		11.8,
		Kind::Sport,
	),
	listed(
		"15560",
		"Rugby",
		"union, team, competitive",
		8.3,
		Kind::Sport,
	),
	listed("15562", "Rugby", "touch, non-competitive", 6.3, Kind::Sport),
	listed("15570", "Shuffleboard", "general", 3.0, Kind::Sport),
	listed(
		"15580",
		"Skateboarding",
		"general, moderate effort",
		5.0,
		Kind::Sport,
	),
	listed("15590", "Skating", "roller", 7.0, Kind::Sport),
	listed(
		"15592",
		"Rollerblading",
		"in-line skating, 14.4 km/h (9.0 mph), recreational pace",
		7.5,
		Kind::Sport,
	),
	listed(
		"15600",
		"Skydiving",
		"skydiving, base jumping, bungee jumping",
		3.5,
		Kind::Sport,
	),
	listed("15610", "Soccer", "casual, general", 7.0, Kind::Sport),
	listed(
		"15620",
		"Softball / baseball",
		"fast or slow pitch, general",
		5.0,
		Kind::Sport,
	),
	listed("15652", "Squash", "general", 7.3, Kind::Sport),
	listed(
		"15660",
		"Table tennis",
		"table tennis, ping pong",
		4.0,
		Kind::Sport,
	),
	listed("15670", "Tai chi, qi gong", "general", 3.5, Kind::Sport),
	listed("15675", "Tennis", "general", 7.3, Kind::Sport),
	listed("15700", "Trampoline", "recreational", 3.5, Kind::Sport),
	listed(
		"15710",
		"Volleyball",
		"non-competitive, 6 - 9 member team, general",
		4.0,
		Kind::Sport,
	),
	listed("15730", "Wrestling", "general", 6.0, Kind::Sport),
	listed("15731", "Wallyball", "general", 7.0, Kind::Sport),
	listed(
		"15732",
		"Track and field",
		"(e.g. shot, discus, hammer throw)",
		4.0,
		Kind::Sport,
	),
	listed(
		"15733",
		"Track and field",
		"(e.g. high jump, long jump, triple jump, javelin, pole vault)",
		6.0,
		Kind::Sport,
	),
	listed(
		"15734",
		"Track and field",
		"(e.g. steeplechase, hurdles)",
		10.0,
		Kind::Sport,
	),
	listed("15740", "Pickleball", "general", 4.8, Kind::Sport),
	listed(
		"15750",
		"Active video games",
		"Wii Sports, Dance Dance Revolution, general",
		3.0,
		Kind::Sport,
	),
	listed("17010", "Backpacking", "general", 7.0, Kind::Sport),
	listed("17080", "Hiking", "cross country", 6.0, Kind::Sport),
	listed("17160", "Walking", "for pleasure", 3.5, Kind::Sport),
	listed("17165", "Walking the dog", "general", 3.0, Kind::Sport),
	listed("17170", "Nordic walking", "general", 4.8, Kind::Sport),
	listed(
		"18070",
		"Canoeing",
		"rowing, for pleasure, general",
		3.5,
		Kind::Water,
	),
	listed(
		"18090",
		"Diving",
		"springboard or platform",
		3.0,
		Kind::Water,
	),
	listed("18100", "Kayaking", "moderate effort", 5.0, Kind::Water),
	listed("18110", "Paddle boat", "general", 4.0, Kind::Water),
	listed(
		"18120",
		"Sailing",
		"boat and board sailing, windsurfing, ice sailing, general",
		3.0,
		Kind::Water,
	),
	listed(
		"18150",
		"Water skiing",
		"water or wakeboarding",
		6.0,
		Kind::Water,
	),
	listed(
		"18200",
		"Diving",
		"skindiving, scuba diving, general",
		7.0,
		Kind::Water,
	),
	listed("18210", "Snorkeling", "general", 5.0, Kind::Water),
	listed(
		"18220",
		"Surfing",
		"body or board, general",
		3.0,
		Kind::Water,
	),
	listed("18225", "Paddle boarding", "standing", 6.0, Kind::Water),
	listed(
		"18350",
		"Swimming",
		"treading water, moderate effort, general",
		3.5,
		Kind::Water,
	),
	listed(
		"18355",
		"Water aerobics",
		"water aerobics, water calisthenics",
		5.5,
		Kind::Water,
	),
	listed("18360", "Water polo", "general", 10.0, Kind::Water),
	listed("19030", "Ice skating", "general", 7.0, Kind::Winter),
	listed("19075", "Skiing", "general", 7.0, Kind::Winter),
	listed(
		"19080",
		"Skiing",
		"cross-country, general",
		7.0,
		Kind::Winter,
	),
	listed(
		"19252",
		"Snow shoveling",
		"by hand, moderate effort",
		5.3,
		Kind::Winter,
	),
	listed("19260", "Snowshoeing", "general", 5.3, Kind::Winter),
];

#[cfg(test)]
mod tests {
	use super::*;
	use crate::fitness::Activities;
	use std::collections::HashSet;

	#[test]
	fn every_activity_has_its_own_code_and_a_plausible_effort() {
		let codes: HashSet<&str> = LISTED.iter().map(|listed| listed.code).collect();
		assert_eq!(codes.len(), LISTED.len());
		for listed in LISTED {
			assert!((1.0..=25.0).contains(&listed.met), "{listed:?}");
		}
		for kind in Kind::ALL {
			assert!(LISTED.iter().any(|listed| listed.kind == kind), "{kind:?}");
		}
	}

	#[test]
	fn every_one_can_be_what_a_workout_was() {
		let activities = Activities::default();
		for listed in LISTED {
			assert!(activities.knows(listed.id()), "{listed:?}");
			let activity = activities.get(listed.id());
			assert_eq!(activity.id, listed.id());
			assert_eq!(activity.is_built_in(), listed.is_built_in(), "{listed:?}");
		}
		assert_eq!(activities.get("15675").name, "Tennis");
		assert_eq!(usual_effort(RUNNING), Some(8.3));
		assert_eq!(usual_effort("15675"), None);
	}

	#[test]
	fn searching_matches_every_word() {
		let found = search("mountain bicycling");
		assert!(found.iter().any(|listed| listed.code == "01009"));
		assert!(search("zorbing").is_empty());
		assert_eq!(search(" ").len(), LISTED.len());
	}
}
