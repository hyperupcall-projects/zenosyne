// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//
// Translated from OpenNutriTracker (see `super`): `meal_text_parser.dart`.

//! "2 eggs, 100g toast, black coffee" as a list of foods and amounts.
//!
//! This reads the plain form without a model. What a model answers goes
//! through the same checks, so neither can put nonsense in the diary.

use super::item::Unit;

const MAX_QUANTITY: f64 = 10_000.0;
const GRAMS_PER_POUND: f64 = 453.592_37;

/// One food mentioned in a text or seen in a photo.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mention {
	/// What to search for.
	pub query: String,
	pub quantity: Option<f64>,
	/// `None` for a bare count: "2 eggs".
	pub unit: Option<Unit>,
	/// What the count counts, when that was said: "slice", "cup".
	pub portion: Option<String>,
}

/// Why an item was left out, with its number in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
	NotAFood(usize),
	TooSmall(usize),
	TooLarge(usize),
}

impl std::fmt::Display for Problem {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		match self {
			Self::NotAFood(item) => write!(f, "Item {item}: not a valid food name"),
			Self::TooSmall(item) => write!(f, "Item {item}: quantity must be greater than 0"),
			Self::TooLarge(item) => {
				write!(f, "Item {item}: quantity must be {MAX_QUANTITY} or less")
			}
		}
	}
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Parsed {
	pub mentions: Vec<Mention>,
	pub problems: Vec<Problem>,
}

/// An amount in one of the units people write, as the unit it is kept in.
fn metric(quantity: f64, unit: &str) -> Option<(f64, Unit)> {
	Some(match unit.to_lowercase().as_str() {
		"g" | "gram" | "grams" | "克" | "g/ml" => (quantity, Unit::Gram),
		"kg" | "千克" => (quantity * 1000.0, Unit::Gram),
		"ml" | "毫升" => (quantity, Unit::Milliliter),
		"l" | "升" => (quantity * 1000.0, Unit::Milliliter),
		"lb" | "lbs" => (quantity * GRAMS_PER_POUND, Unit::Gram),
		"oz" => (quantity, Unit::Ounce),
		"fl.oz" | "fl oz" => (quantity, Unit::FluidOunce),
		"serving" | "servings" => (quantity, Unit::Serving),
		_ => return None,
	})
}

/// Whether a name can be a food's: it has at least one letter.
pub fn is_food_name(name: &str) -> bool {
	name.chars().any(char::is_alphabetic)
}

/// Splits at line ends and list punctuation. A comma between digits is a
/// decimal comma.
fn segments(input: &str) -> Vec<&str> {
	let mut result = Vec::new();
	let mut start = 0;
	let mut before = None;
	let mut characters = input.char_indices().peekable();
	while let Some((index, character)) = characters.next() {
		let next = characters.peek().map(|(_, next)| *next);
		let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
		let separates = match character {
			';' | '+' | '\n' | '、' | '，' | '；' => true,
			',' => !(digit(before) && digit(next)),
			_ => false,
		};
		if separates {
			result.push(&input[start..index]);
			start = index + character.len_utf8();
		}
		before = Some(character);
	}
	result.push(&input[start..]);
	result
		.into_iter()
		.map(str::trim)
		.filter(|segment| !segment.is_empty())
		.collect()
}

/// Scripts written without spaces, where an amount touches the food's name.
fn unspaced(character: char) -> bool {
	matches!(character, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}')
}

/// Longest first, so that "ml" is not read as "m" and "l".
const UNITS: [&str; 15] = [
	"servings", "serving", "fl.oz", "fl oz", "毫升", "千克", "lbs", "kg", "lb", "ml", "oz", "克",
	"升", "g", "l",
];

/// The length of the number `text` starts with.
fn number_length(text: &str) -> usize {
	let sign = usize::from(text.starts_with('-'));
	let digits = |from: usize| {
		text[from..]
			.find(|c: char| !c.is_ascii_digit())
			.unwrap_or(text.len() - from)
	};
	let whole = digits(sign);
	if whole == 0 {
		return 0;
	}
	let end = sign + whole;
	if text[end..].starts_with(['.', ',']) {
		let fraction = digits(end + 1);
		if fraction > 0 {
			return end + 1 + fraction;
		}
	}
	end
}

fn number(text: &str) -> Option<f64> {
	text.replace(',', ".").parse().ok()
}

fn starts_with_unit(text: &str) -> Option<&'static str> {
	UNITS.into_iter().find(|unit| {
		text.get(..unit.len())
			.is_some_and(|start| start.eq_ignore_ascii_case(unit))
	})
}

/// "100g toast" or "100 g toast".
fn leading_amount(segment: &str) -> Option<(f64, Option<&'static str>, &str)> {
	let length = number_length(segment);
	let quantity = number(&segment[..length])?;
	let rest = &segment[length..];
	let ends = |rest: &str| rest.starts_with(char::is_whitespace) || rest.starts_with(unspaced);
	let after = rest.trim_start();
	if let Some(unit) = starts_with_unit(after) {
		let name = &after[unit.len()..];
		if ends(name) && !name.trim().is_empty() {
			return Some((quantity, Some(unit), name.trim()));
		}
	}
	(ends(rest) && !after.is_empty()).then_some((quantity, None, after))
}

/// "toast 100g".
fn trailing_amount(segment: &str) -> Option<(f64, Option<&'static str>, &str)> {
	let mut unit = None;
	let mut body = segment;
	for known in UNITS {
		let Some(start) = segment.len().checked_sub(known.len()) else {
			continue;
		};
		if segment
			.get(start..)
			.is_some_and(|end| end.eq_ignore_ascii_case(known))
			&& segment[..start]
				.trim_end()
				.ends_with(|c: char| c.is_ascii_digit())
		{
			unit = Some(known);
			body = segment[..start].trim_end();
			break;
		}
	}
	let start = body
		.rfind(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',' | '-')))
		.map(|index| index + body[index..].chars().next().map_or(1, char::len_utf8))?;
	let quantity = &body[start..];
	if quantity.is_empty() || number_length(quantity) != quantity.len() {
		return None;
	}
	let name = &body[..start];
	(name.ends_with(char::is_whitespace) || name.ends_with(unspaced))
		.then(|| number(quantity).map(|quantity| (quantity, unit, name.trim())))
		.flatten()
}

/// Reads a typed list without a model.
pub fn parse(input: &str) -> Parsed {
	check(segments(input).into_iter().map(|segment| {
		let (quantity, unit, name) = leading_amount(segment)
			.or_else(|| trailing_amount(segment))
			.map_or((None, None, segment), |(quantity, unit, name)| {
				(Some(quantity), unit, name)
			});
		Raw {
			query: name.to_owned(),
			quantity,
			unit: unit.map(str::to_owned),
			portion: None,
		}
	}))
}

/// Whether the text says a unit anywhere. If not, one in a model's answer
/// was made up.
pub fn states_a_unit(input: &str) -> bool {
	segments(input).into_iter().any(|segment| {
		leading_amount(segment)
			.or_else(|| trailing_amount(segment))
			.is_some_and(|(_, unit, _)| unit.is_some())
	})
}

/// An item before it is checked, as typed or as a model gave it.
#[derive(Debug, Clone, Default)]
pub(super) struct Raw {
	pub query: String,
	pub quantity: Option<f64>,
	pub unit: Option<String>,
	pub portion: Option<String>,
}

pub(super) fn check(items: impl IntoIterator<Item = Raw>) -> Parsed {
	let mut parsed = Parsed::default();
	for (index, raw) in items.into_iter().enumerate() {
		let item = index + 1;
		let query = raw.query.trim();
		if !is_food_name(query) {
			parsed.problems.push(Problem::NotAFood(item));
			continue;
		}
		let amount = raw.quantity.filter(|quantity| quantity.is_finite());
		let (quantity, unit) = match (amount, raw.unit.as_deref()) {
			(Some(quantity), Some(unit)) => match metric(quantity, unit) {
				Some((quantity, unit)) => (Some(quantity), Some(unit)),
				None => (Some(quantity), None),
			},
			(quantity, _) => (quantity, None),
		};
		if quantity.is_some_and(|quantity| quantity <= 0.0) {
			parsed.problems.push(Problem::TooSmall(item));
			continue;
		}
		if quantity.is_some_and(|quantity| quantity > MAX_QUANTITY) {
			parsed.problems.push(Problem::TooLarge(item));
			continue;
		}
		parsed.mentions.push(Mention {
			query: query.to_owned(),
			quantity,
			unit,
			portion: raw.portion.filter(|portion| is_food_name(portion)),
		});
	}
	parsed
}

#[cfg(test)]
mod tests {
	use super::*;

	fn read(input: &str) -> Vec<(String, Option<f64>, Option<Unit>)> {
		parse(input)
			.mentions
			.into_iter()
			.map(|mention| (mention.query, mention.quantity, mention.unit))
			.collect()
	}
	fn one(input: &str) -> (String, Option<f64>, Option<Unit>) {
		let mut found = read(input);
		assert_eq!(found.len(), 1, "{input}");
		found.remove(0)
	}

	#[test]
	fn a_list_becomes_foods_with_amounts() {
		assert_eq!(
			read("2 eggs, 100g toast; black coffee\n0,5 l milk + 1 kg rice"),
			[
				("eggs".into(), Some(2.0), None),
				("toast".into(), Some(100.0), Some(Unit::Gram)),
				("black coffee".into(), None, None),
				("milk".into(), Some(500.0), Some(Unit::Milliliter)),
				("rice".into(), Some(1000.0), Some(Unit::Gram)),
			]
		);
	}

	#[test]
	fn the_amount_may_come_last() {
		assert_eq!(
			one("toast 100 g"),
			("toast".into(), Some(100.0), Some(Unit::Gram))
		);
		assert_eq!(one("eggs 2"), ("eggs".into(), Some(2.0), None));
		assert_eq!(one("beef 0.5lb").1, Some(0.5 * GRAMS_PER_POUND));
	}

	#[test]
	fn text_without_spaces_is_read_too() {
		assert_eq!(
			read("牛奶200毫升、100克米饭"),
			[
				("牛奶".into(), Some(200.0), Some(Unit::Milliliter)),
				("米饭".into(), Some(100.0), Some(Unit::Gram)),
			]
		);
	}

	#[test]
	fn a_unit_is_not_mistaken_for_the_start_of_a_word() {
		assert_eq!(one("2 lemons"), ("lemons".into(), Some(2.0), None));
		assert_eq!(one("3 grapes"), ("grapes".into(), Some(3.0), None));
		assert_eq!(one("7up").0, "7up");
		assert_eq!(one("milk 3.5%").0, "milk 3.5%");
	}

	#[test]
	fn impossible_items_are_named_and_left_out() {
		let parsed = parse("0 eggs, 20000 g rice, 123, toast, -2 pears");
		assert_eq!(
			parsed.problems,
			[
				Problem::TooSmall(1),
				Problem::TooLarge(2),
				Problem::NotAFood(3),
				Problem::TooSmall(5),
			]
		);
		assert_eq!(parsed.mentions.len(), 1);
		assert!(parsed.problems[0].to_string().starts_with("Item 1"));
	}

	#[test]
	fn a_stated_unit_is_noticed() {
		assert!(states_a_unit("eggs, 100g toast"));
		assert!(!states_a_unit("2 eggs and toast"));
	}

	#[test]
	fn odd_text_never_panics() {
		for text in [
			"", " ", ",", "-", "1", "1,", ",5", "é", "5é", "1.2.3 x", "g", "10g", "毫升",
		] {
			parse(text);
			states_a_unit(text);
		}
	}
}
