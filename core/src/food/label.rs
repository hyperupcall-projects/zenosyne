//! A package's nutrition facts, from the lines of text in a photo of it.
//!
//! Text recognition ([`crate::ocr`]) says what is printed and where. This puts
//! it together: which number belongs to which nutrient, and whether it is for
//! 100 g or for a serving. Labels are tables, lists or a paragraph, in one
//! language or in several at once, and a few letters are always misread.
//! Nothing is estimated: what is not found stays unknown, and the person checks
//! the rest.

use super::item::Food;
use super::nutrients::{Nutrient, Nutrients};
use crate::ocr::Line;
use crate::units::KJ_PER_KCAL;

/// Salt is two fifths sodium.
const SODIUM_MG_PER_SALT_G: f64 = 400.0;
/// More energy than 100 g of pure fat has.
const MOST_KCAL: f64 = 930.0;
/// What an adult is said to need in a day, which labels print under the table.
const DAILY_KCAL: [f64; 2] = [2000.0, 2500.0];
const DAILY_KJ: f64 = 8400.0;

/// What a word on a label announces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Name {
	Of(Nutrient),
	Salt,
	/// How much a serving is.
	Serving,
	/// How many of them there are.
	Servings,
	/// Something with a value of its own that is not kept.
	Other,
}

use Name::{Of, Other, Salt, Serving, Servings};

/// The names in the languages of most packages, as [`squashed`] leaves them.
/// Short ones only count as whole words; see [`named`].
const NAMES: &[(Name, &[&str])] = &[
	(
		Of(Nutrient::Energy),
		&[
			"energy",
			"energie",
			"energia",
			"energi",
			"energetic",
			"energetico",
			"energetique",
			"energetyczna",
			"energeticka",
			"calories",
			"calorias",
			"calorie",
			"kalorien",
			"brennwert",
		],
	),
	(
		Of(Nutrient::Fat),
		&[
			"totalfat",
			"fat",
			"fats",
			"fett",
			"fedt",
			"matieresgrasses",
			"matieregrasse",
			"graisses",
			"lipides",
			"lipidos",
			"lipidi",
			"grassi",
			"grasas",
			"grasa",
			"gorduras",
			"vetten",
			"vet",
			"rasva",
			"rasvaa",
			"tluszcz",
			"tuszcz",
			"thuszcz",
			"tuky",
			"tuk",
			"zsir",
			"grasimi",
		],
	),
	(
		Of(Nutrient::SaturatedFat),
		&[
			"saturatedfat",
			"saturated",
			"saturates",
			"satfat",
			"saturi",
			"satures",
			"saturadas",
			"saturados",
			"saturada",
			"acidesgras",
			"acidigrassi",
			"acidosgrasos",
			"acidosgordos",
			"gesattigt",
			"verzadigd",
			"mattatfett",
			"mattat",
			"mattade",
			"mettet",
			"mettede",
			"maettede",
			"tyydyttynyt",
			"kwasynasycone",
			"nasycone",
			"nasycene",
			"nasytene",
			"telitett",
		],
	),
	(
		Of(Nutrient::TransFat),
		&["transfat", "transfett", "transfats", "grasastrans"],
	),
	(
		Of(Nutrient::Carbs),
		&[
			"totalcarbohydrate",
			"totalcarb",
			"carbohydrate",
			"carbohidratos",
			"carbohydrates",
			"carbs",
			"glucides",
			"carboidrati",
			"carboidratos",
			"hidratosdecarbono",
			"hidratos",
			"hydratosdecarbono",
			"kohlenhydrat",
			"koolhydraten",
			"kolhydrat",
			"kulhydrat",
			"karbohydrat",
			"hiilihydraat",
			"weglowodany",
			"sacharidy",
			"szenhidrat",
			"glucide",
		],
	),
	(
		Of(Nutrient::Sugars),
		&[
			"totalsugars",
			"sugars",
			"sugar",
			"zucker",
			"sucres",
			"zuccheri",
			"azucares",
			"acucares",
			"suikers",
			"sockerarter",
			"socker",
			"sukkerarter",
			"sukker",
			"sokereita",
			"sokeria",
			"cukry",
			"cukor",
			"zaharuri",
		],
	),
	(
		Of(Nutrient::Fiber),
		&[
			"dietaryfiber",
			"dietaryfibre",
			"fiber",
			"fibre",
			"fibres",
			"fibra",
			"fibras",
			"fibrealimentari",
			"ballaststoffe",
			"voedingsvezel",
			"vezels",
			"kostfiber",
			"kostfibre",
			"ravintokuitu",
			"ravintokuitua",
			"blonnik",
			"vlaknina",
		],
	),
	(
		Of(Nutrient::Protein),
		&[
			"protein",
			"proteins",
			"proteine",
			"proteines",
			"proteinas",
			"proteiini",
			"eiweiss",
			"eiwit",
			"eiwitten",
			"bialko",
			"biatko",
			"bilkoviny",
			"feherje",
		],
	),
	(
		Salt,
		&[
			"salt", "salz", "sel", "sale", "sal", "zout", "suola", "suolaa", "sol",
		],
	),
	(Of(Nutrient::Sodium), &["sodium", "natrium", "sodio"]),
	(
		Of(Nutrient::Cholesterol),
		&["cholesterol", "cholest", "colesterol"],
	),
	(
		Of(Nutrient::Potassium),
		&["potassium", "potas", "kalium", "potasio"],
	),
	(
		Of(Nutrient::Calcium),
		&["calcium", "calcio", "kalzium", "kalcium", "kalsium"],
	),
	(
		Of(Nutrient::Iron),
		&["iron", "eisen", "ferro", "hierro", "ijzer"],
	),
	(Of(Nutrient::VitaminD), &["vitamind", "vitd"]),
	(
		Serving,
		&[
			"servingsize",
			"servsize",
			"portionsize",
			"serving",
			"portion",
			"portie",
			"porzione",
			"porcion",
			"racion",
			"porcao",
			"porcja",
			"porsjon",
			"annos",
		],
	),
	(
		Servings,
		&[
			"servingspercontainer",
			"servingspercont",
			"servingsperpack",
			"servings",
		],
	),
	(
		Other,
		&[
			"caloriesfromfat",
			"caloriesfat",
			"calfromfat",
			"fatcalories",
			"fatcal",
			"includes",
			"addedsugar",
			"unsaturated",
			"monounsaturated",
			"polyunsaturated",
			"insaturi",
			"monoinsaturi",
			"polinsaturi",
			"insatures",
			"monoinsatures",
			"polyinsatures",
			"insaturadas",
			"insaturados",
			"monoinsaturad",
			"poliinsaturad",
			"ungesattigt",
			"einfachungesattigt",
			"mehrfachungesattigt",
			"onverzadigd",
			"enkelvoudigonverzadigd",
			"meervoudigonverzadigd",
			"enkelomattat",
			"fleromattat",
			"starch",
			"starke",
			"amidon",
			"polyols",
			"polioli",
			"mehrwertigealkohole",
			"lactose",
			"laktose",
			"laktoosia",
			"laktos",
			"omega",
			"vitamin",
			"vitamina",
			"vitamine",
			"vitamins",
			"witamina",
			"phosphorus",
			"magnesium",
			"zinc",
			"niacin",
			"riboflavin",
			"thiamin",
			"iodine",
			"netweight",
			"netwt",
		],
	),
];

/// Names up to this long have to be whole words: "sel" is not in "selection".
const SHORT: usize = 7;

/// Words before the amount that a column is for.
const PER: [&str; 17] = [
	"per", "pro", "je", "pour", "por", "par", "pr", "for", "cada", "na", "w", "za", "pe", "avg",
	"auf", "sur", "ogni",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unit {
	Gram,
	Milligram,
	Microgram,
	Milliliter,
	Kcal,
	Kj,
	Percent,
	/// None is printed, or it cannot be read.
	Unknown,
}

/// A number, and where in the picture it is.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Value {
	number: f64,
	unit: Unit,
	/// Its last digit is a 9, which may be a "g".
	doubtful: bool,
	x: f32,
}

#[derive(Debug, Clone, PartialEq)]
enum Part {
	Name(Name),
	Value(Value),
	/// "per", before an amount.
	Per,
	/// A unit by itself, which is that of the numbers after it: "Fat (g)".
	Unit(Unit),
}

/// Letters only, in lower case and without accents.
fn squashed(text: &str) -> String {
	text.chars().filter_map(folded).flatten().collect()
}

/// A letter as `squashed` leaves it, which can be two. `None` for the rest.
fn folded(letter: char) -> Option<std::vec::IntoIter<char>> {
	let one = |letters: &str| Some(letters.chars().collect::<Vec<_>>().into_iter());
	let lower = letter.to_lowercase().next().unwrap_or(letter);
	match lower {
		'a'..='z' => one(lower.encode_utf8(&mut [0; 4])),
		'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ą' | 'ă' | 'ā' => one("a"),
		'æ' => one("ae"),
		'ç' | 'ć' | 'č' => one("c"),
		'ď' | 'đ' => one("d"),
		'è' | 'é' | 'ê' | 'ë' | 'ę' | 'ě' | 'ē' => one("e"),
		'ì' | 'í' | 'î' | 'ï' | 'ı' | 'ī' => one("i"),
		'ł' | 'ľ' | 'ĺ' => one("l"),
		'ñ' | 'ń' | 'ň' => one("n"),
		'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ő' => one("o"),
		'œ' => one("oe"),
		'ř' | 'ŕ' => one("r"),
		'ś' | 'š' | 'ş' | 'ș' => one("s"),
		'ß' | 'β' => one("ss"),
		'ť' | 'ţ' | 'ț' => one("t"),
		'ù' | 'ú' | 'û' | 'ü' | 'ů' | 'ű' | 'ū' => one("u"),
		'ý' | 'ÿ' => one("y"),
		'ź' | 'ż' | 'ž' => one("z"),
		_ => None,
	}
}

/// How many letters of a long name may be misread.
fn slips(length: usize) -> usize {
	match length {
		0..=5 => 0,
		6..=11 => 1,
		_ => 2,
	}
}

/// The name that `letters` begin with, and its length. `ends` says whether a
/// word ends after so many letters.
fn named(letters: &[char], starts: bool, ends: impl Fn(usize) -> bool) -> Option<(Name, usize)> {
	let mut best: Option<(Name, usize, usize)> = None;
	for (name, words) in NAMES {
		for word in *words {
			let length = word.len();
			if length > letters.len() || (length <= SHORT && !(starts && ends(length))) {
				continue;
			}
			// In the middle of a word only what cannot be anything else. And
			// "vatten" is not a misread "vetten".
			let alike = word.chars().zip(letters).take(2).all(|(a, b)| a == *b);
			let allowed = match starts && (alike || length > SHORT) {
				true => slips(length),
				false => 0,
			};
			let wrong = word
				.chars()
				.zip(letters)
				.filter(|(one, other)| one != *other)
				.take(allowed + 1)
				.count();
			// A longer name has to be worth its misread letters.
			let better =
				best.is_none_or(|(_, longest, slipped)| length + 2 * slipped > longest + 2 * wrong);
			if wrong <= allowed && better {
				best = Some((*name, length, wrong));
			}
		}
	}
	best.map(|(name, length, _)| (name, length))
}

/// The unit that `rest` begins with, and how many characters it takes.
fn unit(rest: &[char]) -> (Unit, usize) {
	let spaces = rest.iter().take_while(|one| **one == ' ').count();
	let word: String = rest[spaces..]
		.iter()
		.take_while(|one| one.is_alphabetic() || matches!(one, '%' | 'µ'))
		.collect();
	let lower = word.to_lowercase();
	let found = |unit, length: usize| (unit, spaces + length);
	let length = word.chars().count();
	if lower.starts_with('%') {
		return found(Unit::Percent, 1);
	}
	match lower.as_str() {
		"g" | "gr" | "gram" | "grams" | "gramm" | "grammes" | "q" => found(Unit::Gram, length),
		"mg" | "mq" => found(Unit::Milligram, length),
		"mcg" | "meg" | "µg" | "μg" | "ug" | "ųg" => found(Unit::Microgram, length),
		"ml" | "mi" | "mlc" => found(Unit::Milliliter, length),
		"cal" | "kal" => found(Unit::Kcal, length),
		// Run into the next word: "0gProtein", "100gproduktu".
		_ if lower.starts_with("mg") => found(Unit::Milligram, 2),
		_ if lower.starts_with("mcg") => found(Unit::Microgram, 3),
		_ if lower.starts_with("ml") => found(Unit::Milliliter, 2),
		_ if lower.starts_with("kc") || lower.starts_with("kea") => {
			found(Unit::Kcal, length.min(4))
		}
		// "kJ" is often read as "kl", "ki" or "k/".
		_ if lower.starts_with('k') && length <= 3 => found(Unit::Kj, length),
		_ if lower.starts_with("kj") || lower.starts_with("kl") => found(Unit::Kj, 2),
		_ if lower.starts_with('g') && !lower.starts_with("gl") => found(Unit::Gram, 1),
		_ => (Unit::Unknown, 0),
	}
}

/// The number at the start of `text`, with its unit.
fn number(text: &[char]) -> Option<(Value, usize)> {
	let mut digits = String::new();
	let mut length = 0;
	// The one of "100 g" is easily taken for a letter too.
	if let ['I' | 'l' | '1', '0' | 'O' | 'o', '0' | 'O' | 'o', rest @ ..] = text
		&& let (found @ (Unit::Gram | Unit::Milliliter), used) = unit(rest)
	{
		let value = Value {
			number: 100.0,
			unit: found,
			doubtful: false,
			x: 0.0,
		};
		return Some((value, 3 + used));
	}
	// A zero before a unit is easily taken for a letter: "Og".
	if matches!(text.first(), Some('O' | 'o' | 'D' | 'Q')) {
		let decimal = matches!(text.get(1), Some('.' | ',')) && text.get(2)?.is_ascii_digit();
		if !decimal
			&& !matches!(
				unit(&text[1..]).0,
				Unit::Gram | Unit::Milligram | Unit::Microgram
			) {
			return None;
		}
		digits.push('0');
		length = 1;
	}
	let mut point = false;
	while let Some(one) = text.get(length) {
		let next = |ahead: usize| text.get(length + ahead).is_some_and(char::is_ascii_digit);
		match one {
			'0'..='9' => digits.push(*one),
			'.' | ',' | '·' if !point && !digits.is_empty() && next(1) => {
				// "2,000 kcal" is two thousand, "0,125 g" is not.
				let grouped =
					*one == ',' && next(2) && next(3) && !next(4) && !digits.starts_with('0');
				if !grouped {
					digits.push('.');
					point = true;
				}
			}
			_ => break,
		}
		length += 1;
	}
	if digits.is_empty() {
		return None;
	}
	let (found, used) = unit(&text[length..]);
	// A dropped point: nobody prints "04 g".
	if !point && digits.len() > 1 && digits.starts_with('0') {
		digits.insert(1, '.');
	}
	let doubtful = found == Unit::Unknown && digits.len() > 1 && digits.ends_with('9');
	Some((
		Value {
			number: digits.parse().ok()?,
			unit: found,
			doubtful,
			x: 0.0,
		},
		length + used,
	))
}

/// What a line of text says, in order. `at` is where a character of it is.
fn parts(text: &str, at: impl Fn(f32) -> f32) -> Vec<Part> {
	let text: Vec<char> = text.chars().collect();
	let mut parts = Vec::new();
	let mut index = 0;
	// Whether a name ends right here, with no space after it.
	let mut named_last = false;
	while index < text.len() {
		let previous = index.checked_sub(1).map(|before| text[before]);
		let starts = previous.is_none_or(|one| !one.is_alphabetic());
		let here = text[index];
		if (here.is_ascii_digit() || starts)
			&& !previous.is_some_and(|one| one.is_ascii_digit())
			&& let Some((value, length)) = number(&text[index..])
		{
			let middle = |from: usize, length: usize| {
				at((from as f32 + length as f32 / 2.0) / text.len() as f32)
			};
			let next = index + length;
			let slash = value.unit == Unit::Unknown
				&& text.get(next) == Some(&'/')
				&& text.get(next + 1).is_some_and(char::is_ascii_digit);
			// "2520/608" under "kJ/kcal" tells by itself what it is.
			if slash
				&& let Some((other, more)) = number(&text[next + 1..])
				&& (KJ_PER_KCAL * 0.95..KJ_PER_KCAL * 1.05).contains(&(value.number / other.number))
				&& other.number >= 5.0
			{
				for (value, unit, x) in [
					(value, Unit::Kj, middle(index, length)),
					(other, Unit::Kcal, middle(next + 1, more)),
				] {
					parts.push(Part::Value(Value { unit, x, ..value }));
				}
				index = next + 1 + more;
				named_last = false;
				continue;
			}
			// A fraction, a date or a code is not an amount.
			let fraction = slash
				|| value.unit == Unit::Unknown
					&& previous == Some('/')
					&& index > 1
					&& text[index - 2].is_ascii_digit();
			let code = previous.is_some_and(char::is_alphabetic)
				&& value.unit == Unit::Unknown
				&& !named_last;
			let price = text[next..].iter().find(|one| **one != ' ') == Some(&'€')
				|| matches!(previous, Some('€' | '£' | '$'));
			if !fraction && !code && !price {
				parts.push(Part::Value(Value {
					x: middle(index, length),
					..value
				}));
			}
			named_last = false;
			index += length.max(1);
			continue;
		}
		named_last = false;
		if !here.is_alphabetic() {
			index += 1;
			continue;
		}
		// The letters from here to the next number, and which characters they
		// come from.
		let mut letters = Vec::new();
		let mut from = Vec::new();
		for (place, one) in text.iter().enumerate().skip(index) {
			if one.is_ascii_digit() || letters.len() > 30 {
				break;
			}
			for letter in folded(*one).into_iter().flatten() {
				letters.push(letter);
				from.push(place);
			}
		}
		let ends = |length: usize| {
			let last = from[length - 1];
			from.get(length).is_none_or(|next| *next > last + 1)
				|| text
					.get(last + 1)
					.is_some_and(|one| one.is_uppercase() && text[last].is_lowercase())
		};
		if let Some((name, length)) = named(&letters, starts, ends) {
			parts.push(Part::Name(name));
			index = from[length - 1] + 1;
			named_last = true;
			continue;
		}
		if starts {
			let word: Vec<char> = text[index..]
				.iter()
				.copied()
				.take_while(|one| one.is_alphabetic())
				.collect();
			let plain = squashed(&word.iter().collect::<String>());
			if PER.contains(&plain.as_str()) {
				parts.push(Part::Per);
				index += word.len();
				continue;
			}
			let (alone, length) = unit(&word);
			if length == word.len() && alone != Unit::Unknown {
				parts.push(Part::Unit(alone));
				index += length;
				continue;
			}
		}
		index += 1;
	}
	parts
}

type Corners = [(f32, f32); 4];

/// A line of text, turned so that the label is upright.
struct Placed<'a> {
	text: &'a str,
	/// Where it is in the picture.
	corners: Corners,
	left: f32,
	right: f32,
	middle: f32,
	height: f32,
	/// How much it still climbs, on a can or a bag.
	slope: f32,
}

impl Placed<'_> {
	fn center(&self) -> f32 {
		(self.left + self.right) / 2.0
	}

	fn width(&self) -> f32 {
		self.right - self.left
	}

	fn parts(&self) -> Vec<Part> {
		parts(self.text, |part| self.left + self.width() * part)
	}
}

/// Turns the lines the way most of the text runs.
fn placed(lines: &[Line]) -> Vec<Placed<'_>> {
	let length = |(ax, ay): (f32, f32), (bx, by): (f32, f32)| (bx - ax).hypot(by - ay);
	let measured: Vec<_> = lines
		.iter()
		.map(|line| {
			let [a, b, c, d] = line.corners;
			let along = ((b.0 + c.0 - a.0 - d.0) / 2.0, (b.1 + c.1 - a.1 - d.1) / 2.0);
			let center = ((a.0 + b.0 + c.0 + d.0) / 4.0, (a.1 + b.1 + c.1 + d.1) / 4.0);
			let height = ((length(a, d) + length(b, c)) / 2.0).max(1.0);
			(line, along, center, height)
		})
		.collect();
	// The sum of the lines' directions counts long ones more.
	let (x, y) = measured.iter().fold((0.0, 0.0), |(x, y), (_, along, ..)| {
		(x + along.0, y + along.1)
	});
	let (cos, sin) = match x.hypot(y) {
		0.0 => (1.0, 0.0),
		size => (x / size, y / size),
	};
	let turned = |(x, y): (f32, f32)| (x * cos + y * sin, y * cos - x * sin);
	measured
		.into_iter()
		.filter_map(|(line, along, center, height)| {
			let (along, center) = (turned(along), turned(center));
			// Text across the label, or upside down on it.
			if along.0 <= along.1.abs() {
				return None;
			}
			Some(Placed {
				text: &line.text,
				corners: line.corners,
				left: center.0 - along.0 / 2.0,
				right: center.0 + along.0 / 2.0,
				middle: center.1,
				height,
				slope: if along.0 > 4.0 * height {
					along.1 / along.0
				} else {
					0.0
				},
			})
		})
		.collect()
}

/// Puts what stands side by side into rows, from the top down.
fn rows(lines: Vec<Placed>) -> Vec<Vec<Placed>> {
	let mut lines = lines;
	lines.sort_by(|a, b| a.left.total_cmp(&b.left));
	let mut row_of: Vec<usize> = Vec::with_capacity(lines.len());
	let mut count = 0;
	for (index, line) in lines.iter().enumerate() {
		// The best neighbor to the left. Following neighbors, and not one
		// height, keeps up with a label that bends.
		let neighbor = lines[..index]
			.iter()
			.enumerate()
			.filter(|(_, left)| left.right < line.left + line.height * 0.5)
			.filter_map(|(place, left)| {
				let height = (left.height + line.height) / 2.0;
				let slope = if left.slope == 0.0 {
					line.slope
				} else {
					left.slope
				};
				let expected = left.middle + slope * (line.center() - left.center());
				let off = (line.middle - expected).abs() / height;
				let gap = (line.left - left.right).max(0.0) / height;
				(off < 0.6).then_some((place, off + gap * 0.02))
			})
			.min_by(|a, b| a.1.total_cmp(&b.1));
		row_of.push(match neighbor {
			Some((place, _)) => row_of[place],
			None => {
				count += 1;
				count - 1
			}
		});
	}
	let mut rows: Vec<Vec<Placed>> = (0..count).map(|_| Vec::new()).collect();
	for (line, row) in lines.into_iter().zip(row_of) {
		rows[row].push(line);
	}
	rows.sort_by(|a, b| a[0].middle.total_cmp(&b[0].middle));
	rows
}

/// A name with the numbers after it.
struct Hit {
	name: Name,
	values: Vec<Value>,
	row: usize,
}

/// What a label says, before one of its columns is chosen.
#[derive(Default)]
struct Read {
	hits: Vec<Hit>,
	/// The amounts of energy, which tell themselves by their unit.
	energy: Vec<(usize, Value)>,
	/// The headings of columns for 100 g or 100 ml, and whether "per" is before
	/// them.
	hundreds: Vec<(usize, Value, bool)>,
	/// How much a serving is.
	servings: Vec<(usize, Value)>,
}

/// How many rows a serving's amount may be under what announces it.
const REACH: usize = 3;

fn read(rows: &[Vec<Placed>]) -> Read {
	let mut found = Read::default();
	// The name whose numbers come next. It lasts to the row below while it has
	// none.
	let mut current: Option<Hit> = None;
	// The last row with "serving" or "per" in it.
	let mut announced: Option<usize> = None;
	for (row, lines) in rows.iter().enumerate() {
		if let Some(hit) = current.take_if(|hit| !hit.values.is_empty() || hit.row + 2 < row) {
			found.hits.push(hit);
		}
		let mut per = false;
		let mut default = Unit::Unknown;
		for part in lines.iter().flat_map(Placed::parts) {
			match part {
				Part::Per => {
					per = true;
					announced = Some(row);
				}
				Part::Unit(unit) => default = unit,
				Part::Name(name @ (Serving | Servings)) => {
					per &= name == Serving;
					announced = Some(row);
					found.hits.extend(current.take());
				}
				Part::Name(name) => {
					per = false;
					// "Saturated" and then "fat" is still the one.
					let same = name == Of(Nutrient::Fat)
						&& current.as_ref().is_some_and(|hit| {
							hit.values.is_empty()
								&& matches!(
									hit.name,
									Other | Of(Nutrient::SaturatedFat | Nutrient::TransFat)
								)
						});
					if same {
						continue;
					}
					default = Unit::Unknown;
					// From here on amounts are those of nutrients.
					if name != Of(Nutrient::Energy) {
						announced = None;
					}
					let next = Hit {
						name,
						values: Vec::new(),
						row,
					};
					found.hits.extend(current.replace(next));
				}
				Part::Value(mut value) => {
					if value.unit == Unit::Unknown && default != Unit::Unknown {
						value.unit = default;
						value.doubtful = false;
					}
					// Energy has no weight, so one after it is a heading.
					let taken = current
						.as_ref()
						.is_some_and(|hit| hit.row == row && hit.name != Of(Nutrient::Energy));
					match value.unit {
						Unit::Kcal | Unit::Kj => found.energy.push((row, value)),
						Unit::Gram | Unit::Milliliter if !taken && value.number == 100.0 => {
							found.hundreds.push((row, value, per));
							per = false;
						}
						Unit::Gram | Unit::Milliliter
							if !taken
								&& value.number > 0.0
								&& (announced.is_some_and(|above| above + REACH >= row)
									|| found.hundreds.last().is_some_and(|last| last.0 == row)) =>
						{
							found.servings.push((row, value));
						}
						// The share of a day comes last, so the name is done.
						Unit::Percent => found.hits.extend(current.take()),
						_ => {
							if let Some(hit) = &mut current {
								hit.values.push(value);
							}
						}
					}
				}
			}
		}
	}
	found.hits.extend(current);
	found
}

/// Which of the numbers in a row are meant.
#[derive(Clone, Copy)]
enum Column {
	First,
	/// The one under this heading.
	At(f32),
}

impl Column {
	fn of(self, values: &[Value]) -> Option<Value> {
		match self {
			Self::First => values.first().copied(),
			Self::At(x) => values
				.iter()
				.min_by(|a, b| (a.x - x).abs().total_cmp(&(b.x - x).abs()))
				.copied(),
		}
	}
}

/// `value` in `unit`. `None` when it cannot be an amount of a nutrient.
/// `grams` says that a number without a unit is likely to have lost its "g".
fn amount(value: Value, unit: &str, grams: bool) -> Option<f64> {
	let per_gram = match unit {
		"mg" => 1e3,
		"µg" => 1e6,
		_ => 1.0,
	};
	Some(match value.unit {
		Unit::Gram => value.number * per_gram,
		Unit::Milligram => value.number * per_gram / 1e3,
		Unit::Microgram => value.number * per_gram / 1e6,
		// The "g" was taken for a 9.
		Unit::Unknown if value.doubtful && grams && unit == "g" => {
			let text = value.number.to_string();
			text[..text.len() - 1].parse().ok()?
		}
		Unit::Unknown => value.number,
		_ => return None,
	})
}

/// A number without the dust of its conversion.
fn tidy(number: f64) -> f64 {
	(number * 1e4).round() / 1e4
}

/// How far the energy is from what the macros hold, as a share of it.
fn off(kcal: f64, macros: Option<f64>) -> f64 {
	macros.map_or(0.0, |macros| (kcal - macros).abs() / macros.max(20.0))
}

/// How many nutrients with an amount make nutrition facts. A list of ingredients
/// also names some, but seldom says how much there is of them.
pub const LEAST_NAMES: usize = 3;
/// How many rows without one may be between two nutrients of one table.
const GAP: usize = 3;

/// The corners of the nutrition facts in these lines, from the start of their
/// text and clockwise, or `None` when there are none.
pub fn outline(lines: &[Line]) -> Option<Corners> {
	let rows = rows(placed(lines));
	let read = read(&rows);
	let mut found: Vec<(usize, Name)> = read
		.hits
		.iter()
		.filter(|hit| matches!(hit.name, Of(_) | Salt) && !hit.values.is_empty())
		.map(|hit| (hit.row, hit.name))
		.chain(
			read.energy
				.iter()
				.map(|(row, _)| (*row, Of(Nutrient::Energy))),
		)
		.collect();
	found.sort_by_key(|(row, _)| *row);
	// What is named elsewhere on the package is not in the table.
	let table = found
		.chunk_by(|(above, _), (below, _)| below - above <= GAP)
		.map(|table| {
			let mut names: Vec<Name> = Vec::new();
			for (_, name) in table {
				if !names.contains(name) {
					names.push(*name);
				}
			}
			(names.len(), table)
		})
		.max_by_key(|(names, _)| *names)
		.filter(|(names, _)| *names >= LEAST_NAMES)?
		.1;
	let (first, last) = (table.first()?.0, table.last()?.0);
	let lines: Vec<&Placed> = rows[first..=last].iter().flatten().collect();

	let along = lines.iter().fold((0.0, 0.0), |(x, y), line| {
		let [a, b, ..] = line.corners;
		(x + b.0 - a.0, y + b.1 - a.1)
	});
	let size = along.0.hypot(along.1).max(f32::EPSILON);
	let (cos, sin) = (along.0 / size, along.1 / size);
	let room = lines.iter().map(|line| line.height).sum::<f32>() / lines.len() as f32 / 2.0;
	let (mut low, mut high) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
	for (x, y) in lines.iter().flat_map(|line| line.corners) {
		let (x, y) = (x * cos + y * sin, y * cos - x * sin);
		low = (low.0.min(x), low.1.min(y));
		high = (high.0.max(x), high.1.max(y));
	}
	let (low, high) = ((low.0 - room, low.1 - room), (high.0 + room, high.1 + room));
	Some(
		[low, (high.0, low.1), high, (low.0, high.1)]
			.map(|(x, y)| (x * cos - y * sin, x * sin + y * cos)),
	)
}

/// The food whose nutrition facts are in these lines, with its values for
/// 100 g or 100 ml. `None` when there are none, and an error when they are of
/// no use.
pub fn read_lines(lines: &[Line]) -> Result<Option<Food>, String> {
	let rows = rows(placed(lines));
	let read = read(&rows);

	// What the values are for. "100 g" can also be what is in the package, but
	// not next to another amount or after "per".
	let beside = |row: usize| read.servings.iter().find(|(other, _)| *other == row);
	let hundred = read
		.hundreds
		.iter()
		.find(|(_, _, per)| *per)
		.or_else(|| {
			let mut hundreds = read.hundreds.iter();
			hundreds.find(|(row, ..)| beside(*row).is_some())
		})
		.or_else(|| read.hundreds.first().filter(|_| read.servings.is_empty()))
		.map(|(row, value, _)| (*row, *value));
	let serving = hundred
		.and_then(|(row, _)| beside(row))
		.or_else(|| read.servings.first())
		.copied();
	let column = hundred.map_or(Column::First, |(_, value)| Column::At(value.x));
	let basis = hundred.or(serving);
	// The list of ingredients above the table names some of the same things.
	let heading = basis.map_or(0, |(row, _)| row.saturating_sub(1));
	let in_order = |hits: &[Hit]| -> Vec<usize> {
		let below = |index: &usize| hits[*index].row >= heading;
		let (below, above): (Vec<_>, Vec<_>) = (0..hits.len()).partition(below);
		below.into_iter().chain(above).collect()
	};
	let order = in_order(&read.hits);
	let hits = |name: Name| {
		order
			.iter()
			.map(|index| &read.hits[*index])
			.filter(move |hit| hit.name == name)
	};
	// Nothing holds more of anything than it weighs.
	let most = basis.map_or(100.0, |(_, value)| value.number) * 1.02;
	let all = || read.hits.iter().flat_map(|hit| &hit.values);
	let grams = all().filter(|value| value.unit == Unit::Gram).count() >= 2
		|| all().filter(|value| value.doubtful).count() >= 3;

	// Units are printed throughout or not at all.
	let choose = |hit: &Hit| {
		let known: Vec<Value> = hit
			.values
			.iter()
			.filter(|value| value.unit != Unit::Unknown)
			.copied()
			.collect();
		column.of(if known.is_empty() {
			&hit.values
		} else {
			&known
		})
	};
	let value_of = |name: Name, unit: &str| {
		let most = match unit {
			"mg" => most * 1e3,
			"µg" => most * 1e6,
			_ => most,
		};
		hits(name)
			.filter_map(|hit| amount(choose(hit)?, unit, grams))
			.find(|value| *value <= most)
			.map(tidy)
	};
	let mut values = Nutrients::default();
	for nutrient in Nutrient::ALL {
		if *nutrient != Nutrient::Energy {
			values.set(*nutrient, value_of(Of(*nutrient), nutrient.unit()));
		}
	}
	// A part that is more than the whole was misread.
	let within = |part: Option<f64>, whole: Option<f64>| {
		part.filter(|part| whole.is_none_or(|whole| *part <= whole * 1.05 + 0.1))
	};
	values.saturated_fat = within(values.saturated_fat, values.fat);
	values.trans_fat = within(values.trans_fat, values.fat);
	values.sugars = within(values.sugars, values.carbs);
	if values.sodium.is_none() {
		values.sodium = value_of(Salt, "g").map(|grams| tidy(grams * SODIUM_MG_PER_SALT_G));
	}

	// Energy is printed twice in Europe. When the two differ, one was misread.
	let macros = match (values.fat, values.carbs, values.protein) {
		(Some(fat), Some(carbs), Some(protein)) => Some(9.0 * fat + 4.0 * (carbs + protein)),
		_ => None,
	};
	let in_column = |unit: Unit| {
		let of_unit = |(row, value): &(usize, Value)| {
			let daily = match unit {
				Unit::Kcal => DAILY_KCAL.contains(&value.number),
				_ => value.number == DAILY_KJ,
			};
			(value.unit == unit && !daily).then_some((*row, *value))
		};
		let all: Vec<_> = read.energy.iter().filter_map(of_unit).collect();
		let first = all.first()?.0;
		let row: Vec<Value> = all
			.into_iter()
			.filter(|(row, _)| *row == first)
			.map(|(_, value)| value)
			.collect();
		column.of(&row).map(|value| value.number)
	};
	let bare = hits(Of(Nutrient::Energy))
		.find_map(|hit| column.of(&hit.values))
		.filter(|value| value.unit == Unit::Unknown)
		.map(|value| value.number);
	values.kcal = [
		in_column(Unit::Kcal),
		in_column(Unit::Kj).map(|kj| kj / KJ_PER_KCAL),
		bare,
	]
	.into_iter()
	.flatten()
	.filter(|kcal| *kcal <= most * MOST_KCAL / 100.0)
	// The first of them, unless another fits much better.
	.reduce(|best, next| {
		if off(best, macros) > 0.25 && off(next, macros) < off(best, macros) / 2.0 {
			next
		} else {
			best
		}
	})
	.map(|kcal| (kcal * 10.0).round() / 10.0);

	let told = [values.kcal, values.fat, values.carbs, values.protein];
	if told.iter().flatten().count() < 2 {
		return Ok(None);
	}

	// In Europe the values for 100 g have to be there, and come first. So with
	// kilojoules it is only the heading that is not in the picture.
	let european = read.energy.iter().any(|(_, value)| value.unit == Unit::Kj);
	let factor = match (hundred, serving) {
		(None, Some((_, serving))) => 100.0 / serving.number,
		(None, None) if !european => {
			return Err("The nutrition facts could be read, but not how much they are for. Take the picture with the serving size in view.".into());
		}
		_ => 1.0,
	};
	let liquid = basis.is_some_and(|(_, value)| value.unit == Unit::Milliliter);
	Ok(Some(Food {
		liquid,
		serving: serving
			.map(|(_, serving)| serving)
			.filter(|serving| (serving.unit == Unit::Milliliter) == liquid)
			.map(|serving| serving.number),
		serving_label: serving_text(&rows).unwrap_or_default(),
		per_100: values.scaled(factor),
		..Food::default()
	}))
}

/// The serving size as it is printed, such as "2/3 cup (55g)".
fn serving_text(rows: &[Vec<Placed>]) -> Option<String> {
	const TITLES: [&str; 3] = ["servingsize", "servsize", "portionsize"];
	for row in rows {
		for (index, line) in row.iter().enumerate() {
			let letters = squashed(line.text);
			let Some(title) = TITLES.iter().find(|title| letters.starts_with(**title)) else {
				continue;
			};
			// What is left of the line after as many letters.
			let mut left = title.len();
			let rest: String = line
				.text
				.chars()
				.skip_while(|one| {
					let letter = folded(*one).is_some();
					let skip = left > 0;
					left -= usize::from(skip && letter);
					skip
				})
				.collect();
			let mut text = rest.trim_start_matches([':', '.', ' ']).trim().to_owned();
			if !text.contains(|one: char| one.is_ascii_digit())
				&& let Some(next) = row.get(index + 1)
			{
				text = next.text.trim().to_owned();
			}
			let fits =
				text.chars().count() <= 40 && text.contains(|one: char| one.is_ascii_digit());
			return fits.then_some(text);
		}
	}
	None
}

#[cfg(test)]
mod tests {
	use super::*;

	/// A label whose rows hold texts at so many letters from the left, turned
	/// by `slope`.
	fn label(slope: f32, rows: &[&[(f32, &str)]]) -> Result<Option<Food>, String> {
		read_lines(&printed(slope, rows))
	}

	fn printed(slope: f32, rows: &[&[(f32, &str)]]) -> Vec<Line> {
		rows.iter()
			.enumerate()
			.flat_map(|(row, texts)| {
				texts.iter().map(move |(left, text)| {
					let (left, top) = (left * 10.0, row as f32 * 30.0);
					let right = left + text.chars().count() as f32 * 10.0;
					let at = |x: f32, y: f32| (x - y * slope + 500.0, y + x * slope + 100.0);
					Line {
						text: (*text).to_owned(),
						score: 1.0,
						corners: [
							at(left, top),
							at(right, top),
							at(right, top + 20.0),
							at(left, top + 20.0),
						],
					}
				})
			})
			.collect()
	}

	#[test]
	fn nutrition_facts_are_outlined_where_they_are() {
		let rows: &[&[(f32, &str)]] = &[
			&[(0.0, "Oat biscuits")],
			&[(0.0, "Ingredients: oats, sugar, salt, milk protein")],
			&[(0.0, "Keep in a dry place")],
			&[(0.0, "Made in Austria")],
			&[(0.0, "Best before: see the lid")],
			&[(0.0, "Energy"), (30.0, "1912 kJ")],
			&[(0.0, "Fat"), (30.0, "16 g")],
			&[(0.0, "Carbohydrate"), (30.0, "66 g")],
			&[(0.0, "Protein"), (30.0, "8.2 g")],
		];
		let [a, b, c, d] = outline(&printed(0.0, rows)).unwrap();
		// From the fifth row to the end, with some room around it.
		assert!((230.0..250.0).contains(&a.1), "{a:?}");
		assert!((360.0..375.0).contains(&d.1), "{d:?}");
		assert!((485.0..500.0).contains(&a.0) && b.0 > 865.0);
		assert_eq!((a.1, b.0), (b.1, c.0), "it is upright");

		// It is as tilted as the label.
		let [a, b, ..] = outline(&printed(0.1, rows)).unwrap();
		let slope = (b.1 - a.1) / (b.0 - a.0);
		assert!((slope - 0.1).abs() < 0.01, "{slope}");
	}

	#[test]
	fn other_text_is_no_nutrition_facts() {
		assert_eq!(outline(&[]), None);
		let ingredients = printed(
			0.0,
			&[
				&[(0.0, "Ingredients: wheat flour, sugar, palm fat")],
				&[(0.0, "salt, skimmed milk protein, fiber")],
				&[(0.0, "Net weight 250 g")],
			],
		);
		assert_eq!(outline(&ingredients), None);
		let two = printed(0.0, &[&[(0.0, "Fat 3 g")], &[(0.0, "Protein 12 g")]]);
		assert_eq!(outline(&two), None);
	}

	fn food(rows: &[&[(f32, &str)]]) -> Food {
		label(0.0, rows).unwrap().expect("nutrition facts")
	}

	#[test]
	fn a_serving_becomes_100_g() {
		let food = food(&[
			&[(0.0, "Nutrition Facts")],
			&[(0.0, "8 servings per container")],
			&[(0.0, "Serving size"), (30.0, "2/3 cup (50g)")],
			&[(0.0, "Calories 230")],
			&[(30.0, "% Daily Value*")],
			&[(0.0, "Total Fat 8g"), (30.0, "10%")],
			&[(2.0, "Saturated Fat 1g"), (30.0, "5%")],
			&[(2.0, "Trans Fat Og")],
			&[(0.0, "Sodium 160mg"), (30.0, "7%")],
			&[(0.0, "Total Carbohydrate 37g"), (30.0, "13%")],
			&[(2.0, "Dietary Fiber 4g"), (30.0, "14%")],
			&[(2.0, "Total Sugars 12g")],
			&[(4.0, "Includes 10g Added Sugars"), (30.0, "20%")],
			&[(0.0, "Protein 3g")],
			&[(0.0, "Iron"), (30.0, "0%")],
			&[(0.0, "2,000 calorie diet.")],
		]);
		assert!(!food.liquid);
		assert_eq!(food.serving, Some(50.0));
		assert_eq!(food.serving_label, "2/3 cup (50g)");
		let values = &food.per_100;
		assert_eq!(values.kcal, Some(460.0));
		assert_eq!(values.fat, Some(16.0));
		assert_eq!(values.saturated_fat, Some(2.0));
		assert_eq!(values.trans_fat, Some(0.0));
		assert_eq!(values.sodium, Some(320.0));
		assert_eq!(values.carbs, Some(74.0));
		assert_eq!(values.fiber, Some(8.0));
		assert_eq!(values.sugars, Some(24.0));
		assert_eq!(values.protein, Some(6.0));
		assert_eq!(values.iron, None);
	}

	#[test]
	fn the_column_for_100_g_is_taken_wherever_it_is() {
		let rows: [&[(f32, &str)]; 8] = [
			&[(20.0, "per Portion 30g"), (40.0, "pro 100 g")],
			&[
				(0.0, "Brennwert"),
				(20.0, "455 kJ/109 kcal"),
				(40.0, "1520 kJ/363 kcal"),
			],
			&[(0.0, "Fett"), (20.0, "0,4 g"), (40.0, "1,2 g")],
			&[(0.0, "davon gesättigte"), (20.0, "0,2 g"), (40.0, "0,7 g")],
			&[(0.0, "Kohlenhydrate"), (20.0, "1,1 g"), (40.0, "3,6 g")],
			&[(0.0, "davon Zucker"), (20.0, "<0,5 g"), (40.0, "1,7 g")],
			&[(0.0, "Eiweiß"), (20.0, "24,9 g"), (40.0, "83 g")],
			&[(0.0, "Salz"), (20.0, "0,06 g"), (40.0, "0,2 g")],
		];
		for slope in [0.0, 0.15, -0.3] {
			let food = label(slope, &rows).unwrap().unwrap();
			assert_eq!(food.serving, Some(30.0));
			assert_eq!(food.per_100.kcal, Some(363.0));
			assert_eq!(food.per_100.fat, Some(1.2));
			assert_eq!(food.per_100.saturated_fat, Some(0.7));
			assert_eq!(food.per_100.carbs, Some(3.6));
			assert_eq!(food.per_100.sugars, Some(1.7));
			assert_eq!(food.per_100.protein, Some(83.0));
			assert_eq!(food.per_100.sodium, Some(80.0));
		}
	}

	#[test]
	fn a_paragraph_is_read_like_a_table() {
		let food = food(&[
			&[(
				0.0,
				"Información Nutricional por 100g: Valor Energético 765.1 kJ/",
			)],
			&[(
				0.0,
				"183.0 Kcal., Grasas 1.0g (de las cuales Saturadas 0.2g), Hidratos",
			)],
			&[(
				0.0,
				"de Carbono 36.5g. Azúcares 0.5g. Fibra Alimentaria 6.5g.",
			)],
			&[(0.0, "Proteinas 5.1g. Sodio 241.7mg")],
		]);
		assert_eq!(food.per_100.kcal, Some(183.0));
		assert_eq!(food.per_100.fat, Some(1.0));
		assert_eq!(food.per_100.saturated_fat, Some(0.2));
		assert_eq!(food.per_100.carbs, Some(36.5));
		assert_eq!(food.per_100.protein, Some(5.1));
		assert_eq!(food.per_100.sodium, Some(241.7));
	}

	#[test]
	fn names_run_over_two_lines_and_units_are_misread() {
		let food = food(&[
			&[(0.0, "DURCHSCHNITTLICHE"), (30.0, "pro"), (40.0, "%RM*")],
			&[(0.0, "NÄHRWERTE"), (30.0, "I00g")],
			&[
				(0.0, "Brennwert kJ/kcal"),
				(30.0, "2520/608"),
				(40.0, "30%"),
			],
			&[(0.0, "Fett"), (30.0, "48,79"), (40.0, "70%")],
			&[(0.0, "davon gesättigte")],
			&[(0.0, "Fettsäuren"), (30.0, "9,3g"), (40.0, "47%")],
			&[(0.0, "Kohlenhydrate"), (30.0, "14,7g")],
			&[(0.0, "Eiweiß"), (30.0, "23,8g")],
			&[(0.0, "(8400kJ/2000kcal)")],
		]);
		assert_eq!(food.per_100.kcal, Some(608.0));
		assert_eq!(food.per_100.fat, Some(48.7));
		assert_eq!(food.per_100.saturated_fat, Some(9.3));
		assert_eq!(food.per_100.protein, Some(23.8));
	}

	#[test]
	fn a_drink_is_for_its_own_amount() {
		let food = food(&[
			&[(0.0, "Per 355 mL / par 355 mL")],
			&[(0.0, "Calories / Calories 160")],
			&[(0.0, "Fat / Lipides 0 g"), (30.0, "0 %")],
			&[(0.0, "Carbohydrate / Glucides 42.6 g"), (32.0, "14%")],
			&[(0.0, "Protein / Protéines 0 g")],
		]);
		assert!(food.liquid);
		assert_eq!(food.serving, Some(355.0));
		assert_eq!(food.per_100.carbs.map(f64::round), Some(12.0));
		assert_eq!(food.per_100.kcal.map(f64::round), Some(45.0));
	}

	#[test]
	fn what_the_values_are_for_has_to_be_known() {
		let american: [&[(f32, &str)]; 3] = [
			&[(0.0, "Calories 230")],
			&[(0.0, "Total Fat 8g")],
			&[(0.0, "Protein 3g")],
		];
		assert!(label(0.0, &american).unwrap_err().contains("serving size"));
		// The values for 100 g come first wherever kilojoules are required.
		let european = food(&[
			&[(0.0, "Energia 205 kJ/49 kcal")],
			&[(0.0, "Grassi 1,6g")],
			&[(0.0, "Proteine 3,4g")],
		]);
		assert_eq!(european.per_100.kcal, Some(49.0));
		assert_eq!(european.serving, None);
	}

	#[test]
	fn other_text_is_no_label() {
		let none = label(
			0.0,
			&[
				&[(0.0, "INGREDIENTS: Potatoes, Vegetable Oil, Salt.")],
				&[(0.0, "KEEP IN A COOL PLACE. BEST BEFORE 12/2027")],
				&[(0.0, "Net Wt 250 g")],
			],
		);
		assert_eq!(none, Ok(None));
		assert_eq!(read_lines(&[]), Ok(None));
	}

	#[test]
	fn what_cannot_be_is_left_out() {
		let food = food(&[
			&[
				(0.0, "Ingredienser: griskött, vatten,"),
				(40.0, "Näringsvärde i 100 g"),
			],
			&[(40.0, "Energi 621 kJ/148 kcal")],
			&[(40.0, "Fett 7,6 g")],
			&[(40.0, "varav mättat 77 g")],
			&[(40.0, "Protein 20 g"), (60.0, "7,29 €")],
			&[(40.0, "Salt 25210")],
		]);
		assert_eq!(food.per_100.fat, Some(7.6));
		assert_eq!(food.per_100.saturated_fat, None);
		assert_eq!(food.per_100.protein, Some(20.0));
		assert_eq!(food.per_100.sodium, None);
	}
}
