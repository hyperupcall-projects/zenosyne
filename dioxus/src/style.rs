//! The stylesheet: `assets/day.css`, under the variables it is written in.
//!
//! The values come from `zenosyne_core::theme`, the same place the iced app's
//! widget styles get them, so the two apps cannot drift apart.

use std::fmt::Write;
use std::sync::LazyLock;

use zenosyne_core::Color;
use zenosyne_core::calendar::colors;
use zenosyne_core::footer;
use zenosyne_core::more_menu::{OVERFLOW, PHONE_ROWS};
use zenosyne_core::theme::calendar::{self, Hue};
use zenosyne_core::theme::{self as look, Elevation, Scheme};

use crate::css_color;

const LAYOUT: &str = include_str!("../assets/day.css");
const CLOCK: &str = include_str!("../assets/clock.css");
const FOCUS: &str = include_str!("../assets/focus.css");

pub static STYLESHEET: LazyLock<String> = LazyLock::new(|| {
	format!(
		"{}{}\n{LAYOUT}\n{CLOCK}\n{FOCUS}",
		fixed_variables(),
		scheme_rules(),
	)
});

/// The bundled fonts, kept out of `STYLESHEET` so the rules stay readable
/// when inspecting the page.
pub static FONT_FACE: LazyLock<String> = LazyLock::new(|| {
	format!(
		"{}\n{}",
		zenosyne_core::fonts::css_font_face(),
		zenosyne_core::fonts::css_mono_font_face()
	)
});

/// Everything a saved preview page needs to look like the app.
#[cfg(test)]
pub fn preview_css() -> String {
	format!("{}\n{}", *FONT_FACE, *STYLESHEET)
}

fn shadow(elevation: Elevation, is_dark: bool) -> String {
	format!(
		"0 {}px {}px {}",
		elevation.y,
		elevation.blur,
		css_color(elevation.color(is_dark))
	)
}

fn scheme_variables(scheme: Scheme, hue: Hue) -> String {
	let palette = hue.extended(scheme);
	let dark = palette.is_dark;
	let high = matches!(scheme, Scheme::LightHighContrast | Scheme::DarkHighContrast);
	let day_today = calendar::day_strip_today(&palette);
	let colors = [
		("bg", palette.background.base.color),
		("text", palette.background.base.text),
		("card", palette.background.weakest.color),
		("on-card", palette.background.weakest.text),
		("hover", palette.background.weaker.color),
		("pressed", palette.background.weak.color),
		("hairline", palette.background.neutral.color),
		("edge", palette.background.strong.color),
		("edge-strong", palette.background.stronger.color),
		("muted", palette.secondary.base.color),
		("accent", palette.primary.base.color),
		("on-accent", palette.primary.base.text),
		(
			"accent-edge",
			look::shade(palette.primary.base.color, look::FILLED_EDGE_SHADE),
		),
		(
			"accent-hover",
			look::shade(palette.primary.base.color, look::FILLED_HOVER_SHADE),
		),
		("accent-soft", palette.primary.weak.color),
		(
			"accent-faint",
			look::tint(
				palette.background.weakest.color,
				palette.primary.base.color,
				look::TODAY_TINT,
			),
		),
		(
			"accent-faint-hover",
			look::tint(
				palette.background.weaker.color,
				palette.primary.base.color,
				look::TODAY_HOVER_TINT,
			),
		),
		(
			"accent-faint-pressed",
			look::tint(
				palette.background.weak.color,
				palette.primary.base.color,
				look::TODAY_PRESS_TINT,
			),
		),
		("on-accent-soft", palette.primary.weak.text),
		("danger", palette.danger.base.color),
		("on-danger", palette.danger.base.text),
		(
			"danger-edge",
			look::shade(palette.danger.base.color, look::FILLED_EDGE_SHADE),
		),
		("danger-soft", palette.danger.weak.color),
		("on-danger-soft", palette.danger.weak.text),
		("success", palette.success.base.color),
		("warning", palette.warning.base.color),
		("warning-soft", palette.warning.weak.color),
		("on-warning-soft", palette.warning.weak.text),
		("day-today", day_today),
		(
			"on-day-today",
			calendar::ink(day_today, palette.background.base.text, high),
		),
	];
	let shadows = [
		("shadow-card", look::CARD),
		("shadow-row", look::ROW),
		("shadow-floating", look::FLOATING),
		("shadow-menu", look::MENU),
		("shadow-button", look::BUTTON),
		("shadow-button-hover", look::BUTTON_HOVERED),
		("shadow-button-press", look::BUTTON_PRESSED),
		("shadow-nav", look::NAV_ACTIVE),
	];

	let mut css = format!("color-scheme: {};", if dark { "dark" } else { "light" });
	for (name, color) in colors {
		let _ = write!(css, "--{name}:{};", css_color(color));
	}
	if dark {
		css.push_str(
			"--clock-dark:100%;--clock-purple:var(--more-braindump);--clock-moon:#c9c4f2;",
		);
	} else {
		css.push_str("--clock-dark:0%;--clock-purple:var(--alarm);--clock-moon:#4a487a;");
	}
	for (name, color) in ["header", "today", "event"]
		.into_iter()
		.zip(look::calendar_page::colors(dark))
	{
		let _ = write!(css, "--calendar-{name}:{};", css_color(color));
	}
	for (shade, color) in look::life_tree::colors(dark).into_iter().enumerate() {
		let _ = write!(css, "--life-leaf-{shade}:{};", css_color(color));
	}
	for (index, color) in look::settings_sliders::colors(dark).into_iter().enumerate() {
		let _ = write!(css, "--settings-slider-{index}:{};", css_color(color));
	}
	css.push_str(&grid_variables(palette.background.base.color, dark));
	let _ = write!(
		css,
		"--gutter-text:{};--day-header-shade:{};--wash-dark:{};--wash-high:{};--wash-depth:{}%;--wash-source-share:{}%;--event-edge-weight:{}%;--shadow-chip:{};--unresolved-tint:{}%;",
		css_color(calendar::ink(
			palette.background.base.color,
			palette.secondary.base.color,
			high
		)),
		css_color(look::DAY_HEADER.color(dark)),
		u8::from(dark),
		u8::from(high),
		calendar::wash_depth(dark, high) * 100.0,
		calendar::wash_source_share(high) * 100.0,
		calendar::edge_weight(high) * 100.0,
		shadow(look::EVENT_CHIP, dark),
		calendar::unresolved_tint(dark, high) * 100.0,
	);
	for (name, elevation) in shadows {
		let _ = write!(css, "--{name}:{};", shadow(elevation, dark));
	}
	for (kind, picture) in footer::LAYERED {
		for (index, layer) in picture(dark).into_iter().enumerate() {
			let _ = write!(
				css,
				"--footer-{kind}-{index}:{};",
				css_color(layer.paint.color())
			);
		}
	}
	css.push_str(&habit_variables(dark));
	css.push_str(&more_variables(dark));
	let _ = write!(
		css,
		"--footer-manual:{};--footer-manual-fill:{};",
		css_color(footer::manual_color(dark)),
		css_color(footer::MANUAL_FILL),
	);
	css
}

/// What the day grid lays over its card, already blended the way the
/// desktop draws it (see [`look::over`]): the hour lines, the outer half of an
/// event's edge, and the two offset copies that stand in for its shadow.
fn grid_variables(card: Color, dark: bool) -> String {
	format!(
		"--hour-line:{};--shadow-event:{};",
		css_color(look::over(card, look::HOUR_LINE)),
		shadow(look::EVENT_CHIP, dark),
	)
}

/// Each More tile's color for one scheme, and the ink drawn on it.
fn more_variables(dark: bool) -> String {
	let mut css = String::new();
	for item in OVERFLOW
		.iter()
		.chain(PHONE_ROWS.iter().flat_map(|row| row.iter()))
	{
		let color = item.color(dark);
		let slug = item.slug();
		let _ = write!(
			css,
			"--more-{slug}:{};--more-ink-{slug}:{};",
			css_color(color),
			css_color(colors::on_color(color))
		);
	}
	css
}

/// Loop's palette and chart grays for one scheme, which the habit screens draw
/// with, as the iced app's charts pick them by whether the theme is dark.
fn habit_variables(dark: bool) -> String {
	let mut css = String::new();
	for index in 0..zenosyne_core::habits::PALETTE_SIZE {
		let color = zenosyne_core::habits::palette_color(index, dark);
		let _ = write!(
			css,
			"--habit-{index}:{};--habit-ink-{index}:{};",
			css_color(color),
			css_color(colors::on_color(color))
		);
	}
	let gray = |light: u8, night: u8| {
		let value = if dark { night } else { light };
		Color::from_rgb8(value, value, value)
	};
	let quiet = gray(0xBD, 0x75);
	for (name, color) in [
		("habit-low", gray(0xE0, 0x42)),
		("habit-medium", gray(0x9E, 0x9E)),
		("habit-quiet", quiet),
		("habit-quiet-ink", colors::on_color(quiet)),
		("habit-day-text", gray(0x75, 0xBD)),
	] {
		let _ = write!(css, "--{name}:{};", css_color(color));
	}
	// Loop's dark theme keeps the page bar black, as a pale color would leave
	// its white text unreadable.
	let _ = write!(css, "--habit-bar-black:{}%;", if dark { 100 } else { 0 });
	css
}

/// What does not change with the theme.
fn fixed_variables() -> String {
	// Each More tile replaces these with its own color.
	let mut css = String::from(":root{--tile:var(--accent);--tile-ink:var(--on-accent);");
	for (name, value) in [
		("radius-card", look::RADIUS_CARD),
		("radius-row", look::RADIUS_ROW),
		("radius-control", look::RADIUS_CONTROL),
		("radius-small", look::RADIUS_SMALL),
		("event-radius", look::EVENT_RADIUS),
		("event-pad-left", look::BLOCK_PADDING),
		("event-pad-right", look::BLOCK_PADDING_RIGHT),
		("needle-radius", look::NEEDLE_RADIUS),
		("gutter", look::GUTTER),
		("action-inset", look::BLOCK_ACTION_INSET),
		("action-radius", look::BLOCK_ACTION_RADIUS),
		("record-width", look::HABIT_RECORD_WIDTH),
		("sleep-timer-width", look::SLEEP_TIMER_WIDTH),
	] {
		let _ = write!(css, "--{name}:{value}px;");
	}
	// Each event supplies its corners; a gesture temporarily overrides them.
	// `initial` leaves the fallback to the event's own corners active.
	css.push_str("--event-corners:var(--event-radius);--gesture-corners:initial;");
	css.push_str("--calendar-swipe-x:0px;--calendar-swipe-duration:180ms;--planner-days:1;");
	// The desktop's panel footer is 26px; a finger gets a little more.
	css.push_str("--footer-height:30px;");
	// A press or an open popup shades the footer button toward its text color.
	css.push_str("--footer-pressed:color-mix(in srgb, var(--on-card) 12%, var(--card));");
	// The width a checkable event's check button takes from its right edge.
	css.push_str("--check-lane:min(32px, 40%);");
	// What a time block, habit or night leaves to its label beside its button.
	let _ = write!(
		css,
		"--action-share:{:.1}%;",
		(1.0 - look::TIME_BLOCK_LABEL_SHARE) * 100.0
	);
	for (name, color) in [
		("scrim", look::SCRIM),
		("event-edge", look::EVENT_EDGE),
		("needle", colors::NEEDLE),
		("alarm", colors::ALARM),
		("pending-border", look::PENDING_BORDER),
	] {
		let _ = write!(css, "--{name}:{};", css_color(color));
	}
	// Each event on the grid sets these for its own color (see `event_colors`);
	// a gesture's preview, which has none, falls back to the plain overlays.
	let _ = write!(
		css,
		"--ev-source:transparent;--ev-source-ink:var(--text);--ev-wash-light:transparent;--ev-wash-dark:transparent;--ev-wash-strength:0;--ev-wash-dim:0;--ev-room-light:0;--ev-room-dark:0;--ev-room-light-hc:0;--ev-room-dark-hc:0;--ev-edge:var(--event-edge);--ev-time:currentColor;--ev-action:{action};--action-width:var(--action-share);",
		action = css_color(look::BLOCK_ACTION),
	);
	// A habit's own color and the ink on it, which each habit sets for itself,
	// and a streak's length against the longest, which each bar sets.
	css.push_str("--hc:var(--accent);--hc-ink:var(--on-accent);--share:1;");
	// How far tuned calendar colors return toward their source, by the
	// strength the settings choose.
	let _ = write!(
		css,
		"--tune-mix:{};",
		calendar::TuneStrength::default().source_mix()
	);
	css.push_str("}\n");
	for strength in calendar::TuneStrength::ALL {
		let _ = writeln!(
			css,
			":root[data-tune-strength=\"{}\"]{{--tune-mix:{};}}",
			strength.id(),
			strength.source_mix()
		);
	}
	css
}

/// One rule per theme. The two `system` choices start on their light scheme
/// and take the dark one when the operating system asks for it.
fn scheme_rules() -> String {
	let mut css = String::new();
	let mut system_dark = String::new();
	for hue in Hue::ALL {
		let hue_selector = if hue == Hue::default() {
			":is(:not([data-hue]),[data-hue=\"warm-paper\"])".to_owned()
		} else {
			format!("[data-hue=\"{}\"]", hue.id())
		};
		let rule = |selector: &str, scheme| {
			format!(
				":root{hue_selector}{selector}{{{}}}\n",
				scheme_variables(scheme, hue)
			)
		};
		let system = ":is(:not([data-theme]),[data-theme=\"system\"])";
		let system_high = "[data-theme=\"system-high-contrast\"]";
		css.push_str(&rule(system, Scheme::Light));
		css.push_str(&rule(system_high, Scheme::LightHighContrast));
		for (name, scheme) in [
			("light", Scheme::Light),
			("light-high-contrast", Scheme::LightHighContrast),
			("dark", Scheme::Dark),
			("dark-high-contrast", Scheme::DarkHighContrast),
		] {
			css.push_str(&rule(&format!("[data-theme=\"{name}\"]"), scheme));
		}
		system_dark.push_str(&rule(system, Scheme::Dark));
		system_dark.push_str(&rule(system_high, Scheme::DarkHighContrast));
	}
	let _ = write!(
		css,
		"@media (prefers-color-scheme: dark){{\n{system_dark}}}\n"
	);
	css
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn every_variable_the_layout_uses_is_defined_by_every_theme() {
		let mut used: Vec<&str> = [LAYOUT, CLOCK]
			.into_iter()
			.flat_map(|css| css.split("var(--").skip(1))
			.map(|rest| rest.split([')', ',', ' ']).next().unwrap())
			.collect();
		used.sort_unstable();
		used.dedup();
		assert!(!used.is_empty());

		let fixed = fixed_variables();
		for scheme in Scheme::ALL {
			let variables = scheme_variables(scheme, Hue::default());
			for name in &used {
				let declared = format!("--{name}:");
				assert!(
					variables.contains(&declared)
						|| fixed.contains(&declared)
						|| LAYOUT.contains(&declared)
						|| CLOCK.contains(&declared),
					"{name} is not defined for {}",
					scheme.name()
				);
			}
		}
	}

	#[test]
	fn the_light_high_contrast_theme_matches_the_desktop_palette() {
		let css = scheme_variables(Scheme::LightHighContrast, Hue::default());
		assert!(css.contains("--card:rgba(250, 250, 250, 1.00);"), "{css}");
		assert!(css.contains("--edge:rgba(100, 100, 100, 1.00);"), "{css}");
		let light = scheme_variables(Scheme::Light, Hue::default());
		let accent = light
			.split("--accent:")
			.nth(1)
			.unwrap()
			.split(';')
			.next()
			.unwrap();
		assert!(css.contains(&format!("--accent:{accent};")), "{css}");
	}

	#[test]
	fn every_saved_theme_name_has_a_rule() {
		let rules = scheme_rules();
		for theme in crate::day::Theme::ALL {
			assert!(
				rules.contains(&format!("[data-theme=\"{}\"]", theme.name())),
				"{}",
				theme.name()
			);
		}
	}
}
