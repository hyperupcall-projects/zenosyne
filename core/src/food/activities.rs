// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//
// Translated from OpenNutriTracker (see `super`):
// `physical_activity_data_source.dart` and `met_calc.dart`.

//! Activities and how much energy they take, selected by OpenNutriTracker
//! from the 2024 Adult Compendium of Physical Activities (Herrmann et al.,
//! <https://pubmed.ncbi.nlm.nih.gov/38242596/>).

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
	/// Typed in, with its own energy.
	Custom,
}

impl Kind {
	pub const ALL: [Self; 7] = [
		Self::Running,
		Self::Bicycling,
		Self::Conditioning,
		Self::Dancing,
		Self::Sport,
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
			Self::Custom => "Custom",
		}
	}

	pub fn emoji(self) -> &'static str {
		match self {
			Self::Running => "🏃",
			Self::Bicycling => "🚴",
			Self::Conditioning => "🏋️",
			Self::Dancing => "💃",
			Self::Sport => "⚽",
			Self::Water => "🏊",
			Self::Winter => "⛷️",
			Self::Custom => "🔥",
		}
	}
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Activity {
	/// Its number in the Compendium.
	pub code: &'static str,
	pub name: &'static str,
	pub description: &'static str,
	/// Metabolic equivalent: kilocalories per kilogram per hour.
	pub met: f64,
	pub kind: Kind,
}

/// The code of an activity typed in by hand.
pub const CUSTOM_CODE: &str = "99999";

/// Energy an activity burned.
pub fn burned_kcal(met: f64, weight_kg: f64, minutes: f64) -> f64 {
	met * weight_kg * minutes / 60.0
}

pub fn by_code(code: &str) -> Option<&'static Activity> {
	ACTIVITIES.iter().find(|activity| activity.code == code)
}

/// The activities matching every word of `query`, or all of them.
pub fn search(query: &str) -> Vec<&'static Activity> {
	let query = query.to_lowercase();
	ACTIVITIES
		.iter()
		.filter(|activity| {
			let text = format!(
				"{} {} {}",
				activity.name,
				activity.description,
				activity.kind.label()
			)
			.to_lowercase();
			query.split_whitespace().all(|word| text.contains(word))
		})
		.collect()
}

const fn activity(
	code: &'static str,
	name: &'static str,
	description: &'static str,
	met: f64,
	kind: Kind,
) -> Activity {
	Activity {
		code,
		name,
		description,
		met,
		kind,
	}
}

pub static ACTIVITIES: &[Activity] = &[
	activity("01015", "Bicycling", "general", 7.5, Kind::Bicycling),
	activity(
		"01009",
		"Bicycling, mountain",
		"general",
		8.5,
		Kind::Bicycling,
	),
	activity("01070", "Unicycling", "general", 5.0, Kind::Bicycling),
	activity(
		"02010",
		"Bicycling, stationary",
		"general",
		7.5,
		Kind::Conditioning,
	),
	activity(
		"02020",
		"Calisthenics",
		"vigorous effort (e.g., pushups, sit-ups, pull-ups, jumping jacks, burpees)",
		7.5,
		Kind::Conditioning,
	),
	activity(
		"02030",
		"Calisthenics",
		"light or moderate effort, general (e.g., back exercises)",
		3.5,
		Kind::Conditioning,
	),
	activity(
		"02040",
		"Circuit training",
		"including kettlebells, some aerobic movement with minimal rest, vigorous intensity",
		7.5,
		Kind::Conditioning,
	),
	activity(
		"02050",
		"Resistance training",
		"weight lifting, free weight, nautilus or universal",
		6.0,
		Kind::Conditioning,
	),
	activity(
		"02055",
		"Resistance training",
		"vigorous effort, powerlifting or bodybuilding",
		6.0,
		Kind::Conditioning,
	),
	activity(
		"02068",
		"Rope skipping",
		"general",
		12.3,
		Kind::Conditioning,
	),
	activity(
		"02080",
		"Rowing machine",
		"moderate effort",
		7.0,
		Kind::Conditioning,
	),
	activity(
		"02090",
		"Elliptical trainer",
		"moderate effort",
		5.0,
		Kind::Conditioning,
	),
	activity(
		"02095",
		"Stair-treadmill ergometer",
		"general",
		9.0,
		Kind::Conditioning,
	),
	activity(
		"02120",
		"Water exercise",
		"water aerobics, water calisthenics",
		5.3,
		Kind::Conditioning,
	),
	activity("02160", "Yoga", "general, hatha", 3.0, Kind::Conditioning),
	activity("02165", "Pilates", "general", 3.0, Kind::Conditioning),
	activity(
		"02170",
		"Stretching",
		"mild, general",
		2.3,
		Kind::Conditioning,
	),
	activity(
		"02210",
		"High intensity interval exercise",
		"moderate effort",
		7.0,
		Kind::Conditioning,
	),
	activity(
		"02214",
		"High intensity interval exercise",
		"burpees, mountain climbers, squat jumps, Tabata, vigorous effort",
		11.0,
		Kind::Conditioning,
	),
	activity("03015", "Aerobic", "general", 7.3, Kind::Dancing),
	activity("12020", "Jogging", "general", 7.0, Kind::Running),
	activity("12150", "Running", "general", 8.3, Kind::Running),
	activity(
		"12180",
		"Running",
		"on treadmill, general",
		8.0,
		Kind::Running,
	),
	activity("15010", "Archery", "non-hunting", 4.3, Kind::Sport),
	activity(
		"15030",
		"Badminton",
		"social singles and doubles, general",
		5.5,
		Kind::Sport,
	),
	activity("15055", "Basketball", "general", 6.0, Kind::Sport),
	activity("15080", "Billiards", "general", 2.5, Kind::Sport),
	activity("15090", "Bowling", "general", 3.0, Kind::Sport),
	activity("15100", "Boxing", "in ring, general", 12.8, Kind::Sport),
	activity("15110", "Boxing", "punching bag", 5.5, Kind::Sport),
	activity("15130", "Broomball", "general", 7.0, Kind::Sport),
	activity(
		"15135",
		"Children's games",
		"(e.g., hopscotch, 4-square, dodgeball, playground apparatus, t-ball, tetherball, marbles, arcade games), moderate effort",
		5.8,
		Kind::Sport,
	),
	activity(
		"15138",
		"Cheerleading",
		"gymnastic moves, competitive",
		6.0,
		Kind::Sport,
	),
	activity(
		"15150",
		"Cricket",
		"batting, bowling, fielding",
		4.8,
		Kind::Sport,
	),
	activity("15160", "Croquet", "general", 3.3, Kind::Sport),
	activity("15170", "Curling", "general", 4.0, Kind::Sport),
	activity("15180", "Darts", "wall or lawn", 2.5, Kind::Sport),
	activity("15192", "Auto racing", "open wheel", 8.5, Kind::Sport),
	activity("15200", "Fencing", "general", 6.0, Kind::Sport),
	activity(
		"15230",
		"Football",
		"touch, flag, general",
		8.0,
		Kind::Sport,
	),
	activity(
		"15235",
		"Football or baseball",
		"playing catch",
		2.5,
		Kind::Sport,
	),
	activity("15240", "Frisbee playing", "general", 3.0, Kind::Sport),
	activity("15255", "Golf", "general", 4.8, Kind::Sport),
	activity("15300", "Gymnastics", "general", 3.8, Kind::Sport),
	activity("15310", "Hacky sack", "general", 4.0, Kind::Sport),
	activity("15320", "Handball", "general", 12.0, Kind::Sport),
	activity("15340", "Hang gliding", "general", 3.5, Kind::Sport),
	activity("15350", "Hockey, field", "general", 7.8, Kind::Sport),
	activity("15360", "Ice hockey", "general", 8.0, Kind::Sport),
	activity("15370", "Horseback riding", "general", 5.5, Kind::Sport),
	activity("15420", "Jai alai", "general", 12.0, Kind::Sport),
	activity(
		"15425",
		"Martial arts",
		"different types, slower pace, novice performers, practice",
		5.3,
		Kind::Sport,
	),
	activity(
		"15430",
		"Martial arts",
		"different types, moderate pace (e.g., judo, jujitsu, karate, kick boxing, tae kwan do, tai-bo, Muay Thai boxing)",
		10.3,
		Kind::Sport,
	),
	activity("15440", "Juggling", "general", 4.0, Kind::Sport),
	activity("15460", "Lacrosse", "general", 8.0, Kind::Sport),
	activity(
		"15465",
		"Lawn bowling",
		"bocce ball, outdoor",
		3.3,
		Kind::Sport,
	),
	activity(
		"15470",
		"Moto-cross",
		"off-road motor sports, all-terrain vehicle, general",
		4.0,
		Kind::Sport,
	),
	activity("15480", "Orienteering", "general", 9.0, Kind::Sport),
	activity("15500", "Paddleball", "casual, general", 6.0, Kind::Sport),
	activity("15510", "Polo", "on horseback", 8.0, Kind::Sport),
	activity("15530", "Racquetball", "general", 7.0, Kind::Sport),
	activity(
		"15533",
		"Climbing",
		"rock or mountain climbing",
		8.0,
		Kind::Sport,
	),
	activity(
		"15544",
		"Rodeo sports",
		"general, moderate effort",
		5.5,
		Kind::Sport,
	),
	activity(
		"15551",
		"Rope jumping",
		"moderate pace, 100-120 skips/min, general, 2 foot skip, plain bounce",
		11.8,
		Kind::Sport,
	),
	activity(
		"15560",
		"Rugby",
		"union, team, competitive",
		8.3,
		Kind::Sport,
	),
	activity("15562", "Rugby", "touch, non-competitive", 6.3, Kind::Sport),
	activity("15570", "Shuffleboard", "general", 3.0, Kind::Sport),
	activity(
		"15580",
		"Skateboarding",
		"general, moderate effort",
		5.0,
		Kind::Sport,
	),
	activity("15590", "Skating", "roller", 7.0, Kind::Sport),
	activity(
		"15592",
		"Rollerblading",
		"in-line skating, 14.4 km/h (9.0 mph), recreational pace",
		7.5,
		Kind::Sport,
	),
	activity(
		"15600",
		"Skydiving",
		"skydiving, base jumping, bungee jumping",
		3.5,
		Kind::Sport,
	),
	activity("15610", "Soccer", "casual, general", 7.0, Kind::Sport),
	activity(
		"15620",
		"Softball / baseball",
		"fast or slow pitch, general",
		5.0,
		Kind::Sport,
	),
	activity("15652", "Squash", "general", 7.3, Kind::Sport),
	activity(
		"15660",
		"Table tennis",
		"table tennis, ping pong",
		4.0,
		Kind::Sport,
	),
	activity("15670", "Tai chi, qi gong", "general", 3.5, Kind::Sport),
	activity("15675", "Tennis", "general", 7.3, Kind::Sport),
	activity("15700", "Trampoline", "recreational", 3.5, Kind::Sport),
	activity(
		"15710",
		"Volleyball",
		"non-competitive, 6 - 9 member team, general",
		4.0,
		Kind::Sport,
	),
	activity("15730", "Wrestling", "general", 6.0, Kind::Sport),
	activity("15731", "Wallyball", "general", 7.0, Kind::Sport),
	activity(
		"15732",
		"Track and field",
		"(e.g. shot, discus, hammer throw)",
		4.0,
		Kind::Sport,
	),
	activity(
		"15733",
		"Track and field",
		"(e.g. high jump, long jump, triple jump, javelin, pole vault)",
		6.0,
		Kind::Sport,
	),
	activity(
		"15734",
		"Track and field",
		"(e.g. steeplechase, hurdles)",
		10.0,
		Kind::Sport,
	),
	activity("15740", "Pickleball", "general", 4.8, Kind::Sport),
	activity(
		"15750",
		"Active video games",
		"Wii Sports, Dance Dance Revolution, general",
		3.0,
		Kind::Sport,
	),
	activity("17010", "Backpacking", "general", 7.0, Kind::Sport),
	activity("17080", "Hiking", "cross country", 6.0, Kind::Sport),
	activity("17160", "Walking", "for pleasure", 3.5, Kind::Sport),
	activity("17165", "Walking the dog", "general", 3.0, Kind::Sport),
	activity("17170", "Nordic walking", "general", 4.8, Kind::Sport),
	activity(
		"18070",
		"Canoeing",
		"rowing, for pleasure, general",
		3.5,
		Kind::Water,
	),
	activity(
		"18090",
		"Diving",
		"springboard or platform",
		3.0,
		Kind::Water,
	),
	activity("18100", "Kayaking", "moderate effort", 5.0, Kind::Water),
	activity("18110", "Paddle boat", "general", 4.0, Kind::Water),
	activity(
		"18120",
		"Sailing",
		"boat and board sailing, windsurfing, ice sailing, general",
		3.0,
		Kind::Water,
	),
	activity(
		"18150",
		"Water skiing",
		"water or wakeboarding",
		6.0,
		Kind::Water,
	),
	activity(
		"18200",
		"Diving",
		"skindiving, scuba diving, general",
		7.0,
		Kind::Water,
	),
	activity("18210", "Snorkeling", "general", 5.0, Kind::Water),
	activity(
		"18220",
		"Surfing",
		"body or board, general",
		3.0,
		Kind::Water,
	),
	activity("18225", "Paddle boarding", "standing", 6.0, Kind::Water),
	activity(
		"18350",
		"Swimming",
		"treading water, moderate effort, general",
		3.5,
		Kind::Water,
	),
	activity(
		"18355",
		"Water aerobics",
		"water aerobics, water calisthenics",
		5.5,
		Kind::Water,
	),
	activity("18360", "Water polo", "general", 10.0, Kind::Water),
	activity("19030", "Ice skating", "general", 7.0, Kind::Winter),
	activity("19075", "Skiing", "general", 7.0, Kind::Winter),
	activity(
		"19080",
		"Skiing",
		"cross-country, general",
		7.0,
		Kind::Winter,
	),
	activity(
		"19252",
		"Snow shoveling",
		"by hand, moderate effort",
		5.3,
		Kind::Winter,
	),
	activity("19260", "Snowshoeing", "general", 5.3, Kind::Winter),
];

#[cfg(test)]
mod tests {
	use super::*;
	use std::collections::HashSet;

	#[test]
	fn every_activity_has_its_own_code_and_a_plausible_effort() {
		let codes: HashSet<&str> = ACTIVITIES.iter().map(|activity| activity.code).collect();
		assert_eq!(codes.len(), ACTIVITIES.len());
		assert!(!codes.contains(CUSTOM_CODE));
		for activity in ACTIVITIES {
			assert!((1.0..=25.0).contains(&activity.met), "{activity:?}");
		}
		for kind in Kind::ALL {
			assert!(
				ACTIVITIES.iter().any(|activity| activity.kind == kind),
				"{kind:?}"
			);
		}
	}

	#[test]
	fn searching_matches_every_word() {
		let found = search("mountain bicycling");
		assert!(found.iter().any(|activity| activity.code == "01009"));
		assert!(search("zorbing").is_empty());
		assert_eq!(search(" ").len(), ACTIVITIES.len());
	}

	#[test]
	fn an_hour_at_one_met_burns_a_kilocalorie_per_kilogram() {
		assert_eq!(burned_kcal(1.0, 70.0, 60.0), 70.0);
		assert_eq!(burned_kcal(7.5, 80.0, 30.0), 300.0);
	}
}
