// SPDX-License-Identifier: GPL-3.0-only
//! Plain water. It is recognized among foods that were said or seen, so that
//! it can go with the day's drinks instead of being looked up as a food.

use super::item::{Food, Portion, Source, Unit};
use super::nutrients::Nutrients;
use super::parser::Mention;
use super::search::{Doubt, Match};

const CODE: &str = "water";

/// What water is drunk from, and how many millilitres that is. The first is
/// taken when nobody said.
const VESSELS: [(&str, f64); 5] = [
	("glass", 250.0),
	("cup", 240.0),
	("bottle", 500.0),
	("mug", 300.0),
	("pint", 473.0),
];

/// A glass, which one press adds.
pub const GLASS_ML: f64 = VESSELS[0].1;

/// Water, as people and models name it.
const NAMES: [&str; 14] = [
	"water",
	"waters",
	"wasser",
	"leitungswasser",
	"mineralwasser",
	"eau",
	"agua",
	"água",
	"acqua",
	"vatten",
	"vann",
	"vand",
	"woda",
	"水",
];

/// What can be said before it without making it another drink.
const BEFORE: [&str; 21] = [
	"a",
	"an",
	"some",
	"the",
	"of",
	"my",
	"plain",
	"still",
	"sparkling",
	"carbonated",
	"mineral",
	"tap",
	"spring",
	"drinking",
	"filtered",
	"bottled",
	"cold",
	"warm",
	"hot",
	"ice",
	"iced",
];

/// Water as a food: it has a volume, and nothing in it to count.
pub fn food() -> Food {
	Food {
		code: CODE.into(),
		name: "Water".into(),
		source: Source::Custom,
		liquid: true,
		portions: VESSELS
			.map(|(label, ml)| Portion {
				label: label.into(),
				grams: ml,
			})
			.into(),
		per_100: Nutrients {
			kcal: Some(0.0),
			carbs: Some(0.0),
			fat: Some(0.0),
			protein: Some(0.0),
			..Nutrients::default()
		},
		..Food::default()
	}
}

/// Whether a food is [`food`].
pub fn is(food: &Food) -> bool {
	food.code == CODE && food.source == Source::Custom
}

/// Whether a product may be plain water, by its name and its energy: "Evian
/// natural mineral water". Only the person can tell it from a flavored one.
pub fn could_be(food: &Food) -> bool {
	food.per_100.kcal.is_none_or(|kcal| kcal <= 1.0)
		&& !food.unweighed
		&& food
			.name
			.to_lowercase()
			.split(|c: char| !c.is_alphabetic())
			.any(|word| NAMES.contains(&word))
}

fn is_vessel(word: &str) -> bool {
	VESSELS.iter().any(|(vessel, _)| {
		word.strip_prefix(vessel)
			.is_some_and(|ending| matches!(ending, "" | "s" | "es"))
	})
}

/// Whether words mean plain water: "a glass of cold water", but not "coconut
/// water" or "watermelon".
fn is_named(words: &str) -> bool {
	let words = words.to_lowercase();
	let mut words = words
		.split(|c: char| !c.is_alphabetic())
		.filter(|word| !word.is_empty())
		.skip_while(|word| BEFORE.contains(word) || is_vessel(word));
	words.next().is_some_and(|word| NAMES.contains(&word)) && words.all(is_vessel)
}

/// The water a mention means, if it is water.
pub fn matching(mention: &Mention) -> Option<Match> {
	if !is_named(&mention.query) {
		return None;
	}
	let mut found = Match::new(mention.clone(), vec![food()]);
	if found.doubt == Some(Doubt::Amount) && !matches!(found.unit, Unit::Portion(_)) {
		(found.amount, found.unit) = (1.0, Unit::Portion(0));
	}
	// Water weighs what it measures, so an amount in grams is one in
	// millilitres.
	if found.unit == Unit::Gram {
		found.unit = Unit::Milliliter;
	}
	Some(found)
}

#[cfg(test)]
mod tests {
	use super::super::parser::parse;
	use super::*;

	fn ml(text: &str) -> Option<f64> {
		let mentions = parse(text).mentions;
		assert_eq!(mentions.len(), 1, "{text}");
		let found = matching(&mentions[0])?;
		let food = found.food().unwrap();
		assert!(is(food));
		Some(found.amount * food.base_per(found.unit).unwrap())
	}

	#[test]
	fn water_is_measured_however_it_is_said() {
		for (text, expected) in [
			("500 ml water", 500.0),
			("0.5 l of water", 500.0),
			("water 330ml", 330.0),
			("300 g water", 300.0),
			("2 glasses of water", 500.0),
			("a cup of cold water", 240.0),
			("1 bottle of sparkling water", 500.0),
			("2 waters", 500.0),
			("a glass of ice water", 250.0),
			("1 water bottle", 500.0),
			("water", 250.0),
			("200 ml Wasser", 200.0),
		] {
			assert_eq!(ml(text), Some(expected), "{text}");
		}
	}

	#[test]
	fn other_drinks_and_foods_are_not_water() {
		for text in [
			"coconut water",
			"watermelon",
			"200 ml tonic water",
			"water ice",
			"water crackers",
			"a glass of milk",
			"tuna in water",
			"a glass",
		] {
			assert_eq!(ml(text), None, "{text}");
		}
	}

	#[test]
	fn a_product_is_only_asked_about_when_it_may_be_water() {
		let product = |name: &str, kcal: Option<f64>| Food {
			name: name.into(),
			per_100: Nutrients {
				kcal,
				..Nutrients::default()
			},
			..Food::default()
		};
		assert!(could_be(&product("Evian natural mineral water", Some(0.0))));
		assert!(could_be(&product("Eau minérale", None)));
		assert!(!could_be(&product("Coconut water", Some(19.0))));
		assert!(!could_be(&product("Zero cola", Some(0.0))));
	}

	#[test]
	fn a_models_portion_counts_too() {
		let mention = Mention {
			query: "water".into(),
			quantity: Some(2.0),
			unit: None,
			portion: Some("bottle".into()),
		};
		let found = matching(&mention).unwrap();
		assert_eq!((found.amount, found.unit), (2.0, Unit::Portion(2)));
		assert_eq!(found.doubt, None);
	}

	#[test]
	fn an_amount_nobody_gave_is_asked_about() {
		let found = matching(&parse("water").mentions[0]).unwrap();
		assert_eq!(found.doubt, Some(Doubt::Amount));
	}
}
