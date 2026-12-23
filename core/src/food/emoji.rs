// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: OpenNutriTracker contributors
//
// Translated from OpenNutriTracker (see `super`): `food_emoji_resolver.dart`.

//! A picture for foods that have no photo.

/// The emoji of a food with this name, or `None` when nothing fits. A wrong
/// picture is worse than none.
///
/// Databases write "Milk, whole", with the food first, so the part before the
/// comma is looked up whole. People write "Rye bread", with the food last, so
/// its last words are tried next.
pub fn emoji(name: &str) -> Option<&'static str> {
	let head = name.split([',', '(']).next()?.trim().to_lowercase();
	let words: Vec<&str> = head.split_whitespace().collect();
	(0..words.len()).find_map(|start| lookup(&words[start..].join(" ")))
}

fn lookup(noun: &str) -> Option<&'static str> {
	NOUNS.iter().find_map(|(emoji, nouns)| {
		nouns
			.iter()
			.any(|known| matches(noun, known))
			.then_some(*emoji)
	})
}

/// Whether `noun` is `known`, its regular plural, or either without spaces.
fn matches(noun: &str, known: &str) -> bool {
	let singular = noun.strip_suffix('s').unwrap_or(noun);
	noun == known
		|| singular == known
		|| (known.contains(' ') && {
			let flat = known.replace(' ', "");
			noun == flat || singular == flat
		})
}

static NOUNS: &[(&str, &[&str])] = &[
	(
		"🥛",
		&[
			"milk",
			"cream",
			"buttermilk",
			"almond milk",
			"soy milk",
			"coconut milk",
			"rice milk",
			"oat milk",
		],
	),
	("🧀", &["cheese"]),
	(
		"🍦",
		&[
			"yogurt",
			"yoghurt",
			"ice cream",
			"frozen yogurt",
			"milk dessert",
		],
	),
	("🧈", &["butter", "almond butter", "sesame butter"]),
	("🥚", &["egg"]),
	("🥩", &["beef", "bison", "venison", "goat"]),
	("🥓", &["pork", "bacon"]),
	("🍖", &["lamb", "veal", "game meat", "ham"]),
	("🍗", &["chicken"]),
	("🦃", &["turkey"]),
	("🦆", &["duck"]),
	("🌭", &["sausage", "hot dog"]),
	(
		"🐟",
		&[
			"fish", "salmon", "tuna", "sea bass", "cod", "herring", "mackerel", "sardine",
			"fish oil",
		],
	),
	("🦐", &["shrimp", "crustacean"]),
	("🦀", &["crab", "crab meat", "seafood"]),
	("🦞", &["lobster"]),
	("🦪", &["mollusk", "oyster", "scallop", "clam"]),
	("🦑", &["squid"]),
	("🍤", &["fried shrimp", "tempura"]),
	("🍞", &["bread"]),
	("🥖", &["baguette"]),
	("🥯", &["bagel"]),
	("🥐", &["croissant"]),
	("🍚", &["rice", "wild rice", "rice flour"]),
	("🍝", &["pasta", "spaghetti"]),
	("🍜", &["noodle", "ramen"]),
	("🥣", &["cereal", "cereals ready-to-eat", "oatmeal"]),
	(
		"🌾",
		&[
			"wheat flour",
			"oat",
			"bulgur",
			"couscous",
			"quinoa",
			"buckwheat",
			"buckwheat flour",
		],
	),
	("🥞", &["pancake", "crepe"]),
	("🧇", &["waffle"]),
	("🫓", &["tortilla", "flatbread"]),
	("🥔", &["potato", "potatoes", "potato flour"]),
	(
		"🍠",
		&["sweet potato", "sweet potatoes", "sweet potato flour"],
	),
	("🌽", &["corn", "maize", "corn flour"]),
	("🍅", &["tomato", "tomatoes"]),
	(
		"🧅",
		&[
			"onion",
			"shallot",
			"leek",
			"onion powder",
			"onion flake",
			"onion ring",
		],
	),
	("🧄", &["garlic", "garlic powder"]),
	("🥕", &["carrot"]),
	("🥦", &["broccoli"]),
	(
		"🥬",
		&["cabbage", "lettuce", "salad green", "greens", "celery"],
	),
	(
		"🍃",
		&["spinach", "kale", "rucola", "arugula", "collard green"],
	),
	("🥒", &["cucumber", "pickle", "zucchini", "courgette"]),
	("🌶️", &["pepper", "chili"]),
	("🍄", &["mushroom", "fungus", "fungi", "truffle"]),
	("🍆", &["eggplant", "aubergine"]),
	("🎃", &["squash", "pumpkin", "pumpkin flour"]),
	("🥑", &["avocado", "guacamole"]),
	(
		"🟢",
		&[
			"pea",
			"pod",
			"edamame",
			"fava bean",
			"soybean",
			"soybean flour",
			"pea flour",
		],
	),
	(
		"🫘",
		&[
			"bean",
			"red bean",
			"black bean",
			"lima bean",
			"chickpea",
			"mung bean",
			"lentil",
		],
	),
	("🎍", &["bamboo shoot", "asparagus"]),
	("🌱", &["sprout", "microgreen"]),
	("🍎", &["apple", "fruit salad"]),
	("🍌", &["banana"]),
	("🍊", &["orange", "clementine", "mandarin"]),
	("🍋", &["lemon", "lime"]),
	("🍇", &["grape"]),
	(
		"🍓",
		&["strawberry", "strawberries", "raspberry", "raspberries"],
	),
	(
		"🫐",
		&["blueberry", "blueberries", "blackberry", "blackberries"],
	),
	("🍒", &["cherry", "cherries"]),
	("🍉", &["watermelon"]),
	("🍈", &["melon"]),
	("🍍", &["pineapple"]),
	("🥭", &["mango"]),
	("🍑", &["peach", "peaches", "nectarine", "apricot"]),
	("🍐", &["pear"]),
	("🥝", &["kiwi", "kiwifruit"]),
	("🥥", &["coconut", "coconut water", "coconut flour"]),
	("🥜", &["nut", "peanut", "almond", "walnut"]),
	(
		"🌰",
		&[
			"seed",
			"chestnut",
			"chia seed",
			"flaxseed",
			"hemp seed",
			"sesame seed",
			"sunflower seed",
			"pumpkin seed",
		],
	),
	("🍬", &["candy", "candies", "sugar"]),
	("🍫", &["chocolate", "baking chocolate", "cocoa", "brownie"]),
	("🍪", &["cookie", "biscuit"]),
	("🍰", &["cake", "dessert", "flan"]),
	("🥧", &["pie", "egg custard"]),
	("🍩", &["donut", "doughnut"]),
	("🧁", &["cupcake", "muffin"]),
	("🍮", &["pudding"]),
	("🍯", &["honey", "syrup"]),
	("🫒", &["oil", "olive oil", "olive"]),
	("🍿", &["popcorn"]),
	("🥨", &["pretzel", "cracker"]),
	("🍟", &["chip", "fries", "french fries", "potato chip"]),
	("🍕", &["pizza"]),
	("🍔", &["burger", "hamburger", "fast food"]),
	("🥪", &["sandwich", "toast", "french toast"]),
	("🌮", &["taco"]),
	(
		"🌯",
		&[
			"burrito",
			"wrap",
			"kebab",
			"gyro",
			"shawarma",
			"doner",
			"falafel wrap",
			"döner",
			"dürüm",
			"doner kebab",
		],
	),
	(
		"🍛",
		&["curry", "curry powder", "butter chicken", "biriyani"],
	),
	("🧆", &["falafel"]),
	("🍣", &["sushi", "sashimi", "nigiri", "maki"]),
	("🍙", &["rice ball", "onigiri"]),
	("🍘", &["rice cracker", "senbei"]),
	("🍲", &["soup", "stew", "chicken noodle"]),
	("🥗", &["salad", "salad dressing"]),
	("🥟", &["dumpling", "ravioli", "pierogi"]),
	(
		"🍳",
		&["egg dish", "omelette", "frittata", "quiche", "fried egg"],
	),
	("☕", &["coffee"]),
	("🍵", &["tea"]),
	("💧", &["water"]),
	(
		"🧃",
		&[
			"juice",
			"orange juice",
			"apple juice",
			"grape juice",
			"grapefruit juice",
			"vegetable juice",
			"lemon juice",
			"lime juice",
			"cherry juice",
			"fruit juice",
			"carrot juice",
			"blackberry juice",
			"blueberry juice",
			"strawberry juice",
			"tomato juice",
			"cranberry juice",
		],
	),
	("🥤", &["soda", "milkshake", "beverage"]),
	("🍺", &["beer"]),
	("🍷", &["wine"]),
	("🍸", &["cocktail"]),
	("🥃", &["whiskey"]),
	("🍼", &["infant formula", "babyfood"]),
	(
		"🧬",
		&[
			"protein",
			"protein powder",
			"amino acid",
			"supplement",
			"rennin",
		],
	),
	("🧂", &["salt"]),
	("🥫", &["sauce", "condiment", "ketchup"]),
	(
		"🌿",
		&[
			"spice",
			"cinnamon",
			"nutmeg",
			"clove",
			"cardamom",
			"cumin",
			"coriander",
			"paprika",
			"turmeric",
			"ginger",
		],
	),
];

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_food_is_found_before_a_comma_or_at_the_end() {
		assert_eq!(emoji("Milk, whole, 3.25% milkfat"), Some("🥛"));
		assert_eq!(emoji("Rye bread"), Some("🍞"));
		assert_eq!(emoji("Bananas"), Some("🍌"));
		assert_eq!(emoji("oliveoil"), Some("🫒"));
		assert_eq!(emoji("Sweet potatoes (baked)"), Some("🍠"));
	}

	#[test]
	fn the_longest_match_wins() {
		assert_eq!(emoji("orange juice"), Some("🧃"));
		assert_eq!(emoji("orange"), Some("🍊"));
	}

	#[test]
	fn an_unknown_food_has_no_picture() {
		assert_eq!(emoji("Seaweed"), None);
		assert_eq!(emoji(""), None);
		assert_eq!(emoji("Milkfish"), None);
	}
}
