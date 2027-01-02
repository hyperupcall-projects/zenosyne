//! The stylesheet: the files in `assets/`, one for each part of the app, under
//! the variables they are written in.
//!
//! The values come from `zenosyne_core::theme`, the same place the iced app's
//! widget styles get them, so the two apps cannot drift apart.

use std::fmt::Write;
use std::sync::LazyLock;

use zenosyne_core::Color;
use zenosyne_core::calendar::colors;
use zenosyne_core::config::AppearanceSettings;
use zenosyne_core::dashboards::chart::Surface;
use zenosyne_core::footer;
use zenosyne_core::hold_menu as hold;
use zenosyne_core::more_menu::{Item, OVERFLOW, PHONE_ROWS};
use zenosyne_core::quick_menu::{self, Page};
use zenosyne_core::theme::calendar::{self, Hue, TuneStrength};
use zenosyne_core::theme::{self as look, Elevation, Scheme};
use zenosyne_core::timeblocking::Priority;

use crate::css_color;

/// The app's own sheets. A later one wins over an earlier one where both style
/// the same thing, so the order matters.
const LAYOUT: &str = concat!(
	include_str!("../assets/base.css"),
	include_str!("../assets/navigation.css"),
	include_str!("../assets/buttons.css"),
	include_str!("../assets/day_header.css"),
	include_str!("../assets/banners.css"),
	include_str!("../assets/day_body.css"),
	include_str!("../assets/day_grid.css"),
	include_str!("../assets/tasks.css"),
	include_str!("../assets/states.css"),
	include_str!("../assets/titles.css"),
	include_str!("../assets/dialogs.css"),
	include_str!("../assets/calendars.css"),
	include_str!("../assets/timetables.css"),
	include_str!("../assets/settings.css"),
	include_str!("../assets/fan.css"),
	include_str!("../assets/settings_rows.css"),
	include_str!("../assets/editors.css"),
	include_str!("../assets/time_span.css"),
	include_str!("../assets/recurrence.css"),
	include_str!("../assets/people.css"),
	include_str!("../assets/wide_windows.css"),
	include_str!("../assets/footer.css"),
	include_str!("../assets/hold_menu.css"),
	include_str!("../assets/quick_menu.css"),
	include_str!("../assets/log.css"),
	include_str!("../assets/add_sheet.css"),
	include_str!("../assets/more_menu.css"),
	include_str!("../assets/app_drawer.css"),
	include_str!("../assets/travel.css"),
	include_str!("../assets/notes.css"),
	include_str!("../assets/habits.css"),
	include_str!("../assets/planning.css"),
	include_str!("../assets/sleep.css"),
	include_str!("../assets/setup.css"),
	include_str!("../assets/warnings.css"),
	include_str!("../assets/calendar_gestures.css"),
	include_str!("../assets/alarms.css"),
	include_str!("../assets/create.css"),
	include_str!("../assets/create_preview.css"),
	include_str!("../assets/about.css"),
	include_str!("../assets/reminders.css"),
	include_str!("../assets/assist.css"),
	include_str!("../assets/clock_rail.css"),
	include_str!("../assets/timeline_actions.css"),
	include_str!("../assets/task_bulk.css"),
	include_str!("../assets/task_lists.css"),
);
const CLOCK: &str = include_str!("../assets/clock.css");
const FOCUS: &str = include_str!("../assets/focus.css");
const SCREEN_TIME: &str = include_str!("../assets/screen_time.css");
const FOOD: &str = include_str!("../assets/food.css");
const FITNESS: &str = include_str!("../assets/fitness.css");
const METRICS: &str = include_str!("../assets/metrics.css");
const DASHBOARDS: &str = include_str!("../assets/dashboards.css");

/// What springs up in the middle of the screen. The two that fill all of it are
/// pages, and do not.
const POPUP: &str = ":is(.modal:not(.create-sheet,.full-sheet),.choice-sheet)";

/// How the page moves, from the same curves and pictures as the desktop.
fn motion_rules() -> String {
	use zenosyne_core::motion::{self, growth};
	format!(
		"\
.life-leaf{{transition:opacity 360ms}}
.life-leaf[data-open=\"false\"]{{opacity:{alpha}}}
{icons}
@keyframes day-picker-left{{from{{translate:-{slide}px;opacity:{faded}}}}}
@keyframes day-picker-right{{from{{translate:{slide}px;opacity:{faded}}}}}
.day-picker-week[data-from=\"left\"]{{animation:day-picker-left {press}ms {spring}}}
.day-picker-week[data-from=\"right\"]{{animation:day-picker-right {press}ms {spring}}}
.day-picker-day::before{{transition:scale {press}ms {spring},opacity {press}ms {ease_out}}}
@keyframes clock-running-in{{from{{translate:0 -{slide}px;opacity:{faded}}}}}
@keyframes nav-clock-in{{from{{scale:0;opacity:0}}}}
.clock-running{{animation:clock-running-in {press}ms {spring}}}
.nav-clock{{animation:nav-clock-in {press}ms {spring}}}
.hold-shadow::before{{transition:transform {back}ms linear}}
.hold-menu[data-pressing] .hold-shadow::before{{transition:transform calc(var(--hold-time) - {wait}ms) linear {wait}ms}}
.hold-boxes{{transition:scale {back}ms {ease_out},opacity {back}ms {ease_out},visibility 0s {back}ms}}
.hold-menu[data-open] .hold-boxes{{transition:scale {press}ms {spring},opacity 60ms}}
@keyframes dialog-in{{from{{scale:{small};opacity:{faded}}}}}
.modal-backdrop>{popup}{{animation:dialog-in {press}ms {spring}}}
.food-camera-frame{{transition:scale {press}ms {spring},opacity {back}ms {ease_out}}}
@keyframes food-camera-box-in{{from{{scale:{grown};opacity:0}}}}
@keyframes food-camera-target-in{{from{{scale:{small};opacity:{faded}}}}}
.food-camera-box{{animation:food-camera-box-in {press}ms {spring}}}
.food-camera-box path{{transition:d {back}ms {ease_out}}}
.food-camera-target{{animation:food-camera-target-in {press}ms {spring}}}
@media (prefers-reduced-motion: reduce){{[data-playing] [class*=\"mv-\"],.day-picker-week[data-from],.clock-running,.nav-clock,.food-camera-box,.food-camera-target,.modal-backdrop>{popup}{{animation:none}}.life-leaf,.day-picker-day::before,.food-camera-frame,.food-camera-box path,.hold-menu :is(.hold-shade,.hold-boxes){{transition:none}}.hold-shadow{{display:none}}.panel-footer [data-pressed]{{background:var(--footer-pressed);transition:none}}}}
[data-motion=\"off\"] [class*=\"mv-\"],[data-motion=\"off\"] :is(.day-picker-week[data-from],.clock-running,.nav-clock,.food-camera-box,.food-camera-target,.modal-backdrop>{popup}){{animation:none}}
[data-motion=\"off\"] :is(.life-leaf,.food-camera-frame,.food-camera-box path),[data-motion=\"off\"] .day-picker-day::before,[data-motion=\"off\"] .hold-menu :is(.hold-shade,.hold-boxes){{transition:none}}
[data-motion=\"off\"] .hold-shadow{{display:none}}
[data-motion=\"off\"] .panel-footer [data-pressed]{{background:var(--footer-pressed);transition:none}}
",
		alpha = growth::BUD_ALPHA,
		back = hold::BACK.as_millis(),
		wait = hold::WAIT.as_millis(),
		slide = 3.0 * motion::PAGE_SLIDE,
		popup = POPUP,
		small = motion::PRESS_SCALE,
		grown = 2.0 - motion::PRESS_SCALE,
		faded = 1.0 - motion::PAGE_FADE,
		press = motion::PRESS.as_millis(),
		spring = motion::css(motion::SPRING),
		ease_out = motion::css(motion::EASE_OUT),
		icons = motion::icon::css(),
	)
}

pub static STYLESHEET: LazyLock<String> = LazyLock::new(|| {
	format!(
		"{}{}\n{LAYOUT}\n{CLOCK}\n{FOCUS}\n{SCREEN_TIME}\n{FOOD}\n{FITNESS}\n{METRICS}\n{DASHBOARDS}\n{}",
		fixed_variables(),
		scheme_rules(),
		motion_rules(),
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

pub(crate) const EVENT_SCHEMES: [(Scheme, &str); 4] = [
	(Scheme::Light, "light"),
	(Scheme::LightHighContrast, "light-high-contrast"),
	(Scheme::Dark, "dark"),
	(Scheme::DarkHighContrast, "dark-high-contrast"),
];

pub(crate) struct EventPalette {
	surfaces: [(Color, Color); EVENT_SCHEMES.len()],
	tuning: Option<TuneStrength>,
}

impl EventPalette {
	pub(crate) fn new(appearance: &AppearanceSettings) -> Self {
		let surfaces = EVENT_SCHEMES.map(|(scheme, _)| {
			let base = appearance.hue.extended(scheme).background.base;
			(base.color, base.text)
		});
		Self {
			surfaces,
			tuning: appearance.calendar_tuning(),
		}
	}

	pub(crate) fn paints(&self, source: Color) -> [[Color; 3]; EVENT_SCHEMES.len()] {
		std::array::from_fn(|index| {
			let (scheme, _) = EVENT_SCHEMES[index];
			let (surface, text) = self.surfaces[index];
			let dark = matches!(scheme, Scheme::Dark | Scheme::DarkHighContrast);
			let high = matches!(scheme, Scheme::LightHighContrast | Scheme::DarkHighContrast);
			let (fill, ink) = calendar::event_paint(source, surface, text, dark, high, self.tuning);
			[fill, ink, calendar::edge(fill, ink, high)]
		})
	}

	/// Emit concrete colors so system theme changes only have to select a scheme.
	///
	/// Only custom properties go inline; the stylesheet paints with them. Android's
	/// WebView dropped an inline `background:var(...)` from blocks whose style
	/// a re-layout patched, leaving them transparent while the same variable
	/// still painted their buttons from the stylesheet.
	pub(crate) fn style(&self, source: Color) -> String {
		let mut css = String::new();
		for ((_, name), [fill, ink, edge]) in EVENT_SCHEMES.into_iter().zip(self.paints(source)) {
			let _ = write!(
				css,
				"--ev-fill-{name}:{};--ev-ink-{name}:{};--ev-edge-{name}:{};",
				css_color(fill),
				css_color(ink),
				css_color(edge),
			);
		}
		css
	}
}

#[cfg(test)]
impl Default for EventPalette {
	fn default() -> Self {
		Self::new(&AppearanceSettings::default())
	}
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
		("scrim-question", look::question_scrim(dark)),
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
		("shadow-tracker", look::TRACKER_CARD),
		("shadow-row", look::ROW),
		("shadow-floating", look::FLOATING),
		("shadow-menu", look::MENU),
		("shadow-button", look::BUTTON),
		("shadow-button-hover", look::BUTTON_HOVERED),
		("shadow-button-press", look::BUTTON_PRESSED),
		("shadow-nav", look::NAV_ACTIVE),
		("shadow-bar", look::BAR),
		("shadow-bar-up", look::BAR.upward()),
		("shadow-round", look::ROUND),
	];

	let mut css = format!("color-scheme: {};", if dark { "dark" } else { "light" });
	for (name, color) in colors {
		let _ = write!(css, "--{name}:{};", css_color(color));
	}
	for priority in Priority::ALL {
		for (selected, suffix) in [(false, ""), (true, "-selected")] {
			let Some(paint) = look::priority::paint(priority, dark, selected) else {
				continue;
			};
			for (token, color) in [
				("fill", paint.fill),
				("ink", paint.ink),
				("edge", paint.edge),
			] {
				let _ = write!(
					css,
					"--priority-{}{suffix}-{token}:{};",
					priority.key(),
					css_color(color),
				);
			}
		}
	}
	if dark {
		css.push_str(
			"--clock-dark:100%;--clock-purple:var(--more-brain-dump);--clock-moon:#c9c4f2;",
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
		"--gutter-text:{};--day-header-shade:{};--shadow-chip:{};--unresolved-tint:{}%;",
		css_color(calendar::ink(
			palette.background.base.color,
			palette.secondary.base.color,
			high
		)),
		css_color(look::DAY_HEADER.color(dark)),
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
	css.push_str(&screen_time_variables(dark));
	css.push_str(&food_variables(dark));
	css.push_str(&crate::dashboards::chart_variables(&Surface {
		card: palette.background.weakest.color,
		text: palette.background.weakest.text,
		quiet: palette.secondary.base.color,
		dark,
	}));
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
/// event's edge, and its shadow.
fn grid_variables(card: Color, dark: bool) -> String {
	format!(
		"--hour-line:{};--shadow-event:{};",
		css_color(look::over(card, look::HOUR_LINE)),
		shadow(look::EVENT_CHIP, dark),
	)
}

/// Each More tile's color for one scheme, and the ink drawn on it. The pages of
/// the quick menus and the logs have tiles too while the footer has none of them,
/// and the clock and
/// the More button are drawn in some of the same colors.
fn more_variables(dark: bool) -> String {
	let mut css = String::new();
	for item in OVERFLOW
		.into_iter()
		.chain(PHONE_ROWS.iter().flat_map(|row| row.iter().copied()))
		.chain(Page::ONLY_HERE.into_iter().filter_map(Page::item))
		.chain([Item::Logs])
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

/// Screen time's group colors for one scheme.
fn screen_time_variables(dark: bool) -> String {
	let mut css = String::new();
	for index in 0..zenosyne_core::screen_time::COLOR_COUNT {
		let _ = write!(
			css,
			"--screen-group-{index}:{};",
			css_color(zenosyne_core::screen_time::group_color(index, dark))
		);
	}
	css
}

/// The macros' colors for one scheme.
fn food_variables(dark: bool) -> String {
	let mut css = String::new();
	for nutrient in zenosyne_core::food::Nutrient::MACROS {
		let _ = write!(
			css,
			"--food-{}:{};",
			nutrient.key(),
			css_color(nutrient.color(dark))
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
		("radius-mark", look::RADIUS_MARK),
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
	css.push_str(
		"--calendar-swipe-x:0px;--calendar-swipe-duration:180ms;--planner-days:1;--preview-days:1;",
	);
	// The app frame sets its own border from the joined border depth setting.
	css.push_str("--app-border-width:0px;");
	// The footer, its round buttons and what they fan out, as big as the desktop's.
	for (name, value) in [
		("footer-height", zenosyne_core::footer::HEIGHT),
		("quick-size", quick_menu::BUTTON),
		("quick-picture", quick_menu::BUTTON_PICTURE),
		("quick-middle", quick_menu::SOURCE),
		("quick-circle", quick_menu::CIRCLE),
	] {
		let _ = write!(css, "--{name}:{value}px;");
	}
	// The boxes that holding a wide button opens, and for `hold_menu.js` how it
	// follows a finger to them.
	for (name, value) in [
		("width", hold::WIDTH),
		("row", hold::ROW),
		("neck", hold::NECK),
		("edge", hold::EDGE),
		("soft", hold::SOFT),
		("slide", hold::SLIDE),
		("above", hold::PAST.0),
		("beside", hold::PAST.1),
	] {
		let _ = write!(css, "--hold-{name}:{value}px;");
	}
	// A press or an open popup shades the footer button toward its text color.
	css.push_str("--footer-pressed:color-mix(in srgb, var(--on-card) 12%, var(--card));");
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
	let _ = write!(css, "--title-size:{}px;", look::TITLE_SIZE);
	let _ = write!(
		css,
		"--ring-lane:{}px;",
		zenosyne_core::calendar::timeline_actions::RING_LANE
	);
	// A row gives the ring that ticks it off a color of its own.
	css.push_str(
		"--ring-color:var(--edge-strong);--ev-time:currentColor;--action-width:var(--action-share);",
	);
	// A habit's own color and the ink on it, which each habit sets for itself,
	// and a streak's length against the longest, which each bar sets.
	css.push_str("--hc:var(--accent);--hc-ink:var(--on-accent);--share:1;");
	css.push_str("}\n");
	css
}

fn event_paint_rule(parent: &str, name: &str) -> String {
	format!(
		"{parent}:is(.grid-event, .all-day-chip, .preview-item, .preview-chip, .preview-block){{--ev-fill:var(--ev-fill-{name},transparent);--ev-ink:var(--ev-ink-{name},var(--text));--ev-edge:var(--ev-edge-{name},var(--event-edge));}}\n"
	)
}

/// One rule per theme. The two `system` choices start on their light scheme
/// and take the dark one when the operating system asks for it.
fn scheme_rules() -> String {
	let system = ":is(:not([data-theme]),[data-theme=\"system\"])";
	let system_high = "[data-theme=\"system-high-contrast\"]";
	let mut css = event_paint_rule("", "light");
	let mut system_dark = String::new();
	for hue in Hue::ALL {
		let hue_selector = if hue == Hue::default() {
			":is(:not([data-hue]),[data-hue=\"cream\"])".to_owned()
		} else {
			format!("[data-hue=\"{}\"]", hue.id())
		};
		let rule = |selector: &str, scheme| {
			format!(
				":root{hue_selector}{selector}{{{}}}\n",
				scheme_variables(scheme, hue)
			)
		};
		css.push_str(&rule(system, Scheme::Light));
		css.push_str(&rule(system_high, Scheme::LightHighContrast));
		for (scheme, name) in EVENT_SCHEMES {
			css.push_str(&rule(&format!("[data-theme=\"{name}\"]"), scheme));
		}
		system_dark.push_str(&rule(system, Scheme::Dark));
		system_dark.push_str(&rule(system_high, Scheme::DarkHighContrast));
	}
	for (_, name) in EVENT_SCHEMES {
		css.push_str(&event_paint_rule(
			&format!(":root[data-theme=\"{name}\"] "),
			name,
		));
	}
	css.push_str(&event_paint_rule(
		&format!(":root{system_high} "),
		"light-high-contrast",
	));
	system_dark.push_str(&event_paint_rule(&format!(":root{system} "), "dark"));
	system_dark.push_str(&event_paint_rule(
		&format!(":root{system_high} "),
		"dark-high-contrast",
	));
	let _ = write!(
		css,
		"@media (prefers-color-scheme: dark){{\n{system_dark}}}\n"
	);
	css
}

#[cfg(test)]
mod main_buttons;

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn every_popup_springs_up_in_the_middle_of_the_screen() {
		let css = &*STYLESHEET;
		let of = |selector: &str| {
			let (_, rest) = css.split_once(&format!("\n{selector} {{")).unwrap();
			rest.split_once('}').unwrap().0
		};
		assert!(of(".modal-backdrop").contains("align-items: center;"));
		for rule in css.split('}') {
			if let Some((selector, body)) = rule.split_once('{') {
				assert!(
					!selector.contains("backdrop") || !body.contains("flex-end"),
					"{selector} is at the foot of the screen"
				);
			}
		}
		let popups = format!(".modal-backdrop>{POPUP}");
		assert!(css.contains(&format!("{popups}{{animation:dialog-in ")));
		// It is still with reduced motion, and with Animations off.
		assert_eq!(css.matches(&popups).count(), 3);
	}

	#[test]
	fn disabling_color_tuning_keeps_the_source_fill_in_every_scheme() {
		let appearance = AppearanceSettings {
			tune_colors: false,
			..Default::default()
		};
		let source = colors::TIME_BLOCK;
		let untuned = EventPalette::new(&appearance).style(source);
		let tuned = EventPalette::default().style(source);
		for (_, name) in EVENT_SCHEMES {
			let original_fill = format!("--ev-fill-{name}:{};", css_color(source));
			assert!(untuned.contains(&original_fill), "{untuned}");
			assert!(!tuned.contains(&original_fill), "{tuned}");
		}
	}

	#[test]
	fn event_colors_are_only_inline_custom_properties() {
		for appearance in [
			AppearanceSettings::default(),
			AppearanceSettings {
				tune_colors: false,
				..Default::default()
			},
		] {
			let css = EventPalette::new(&appearance).style(colors::TIME_BLOCK);
			for declaration in css.split(';').filter(|part| !part.is_empty()) {
				assert!(declaration.starts_with("--"), "{declaration} in {css}");
				assert!(!declaration.contains("var("), "{declaration} in {css}");
			}
		}
		for rule in [".grid-event {", ".all-day-chip {"] {
			let body = LAYOUT
				.split_once(rule)
				.unwrap()
				.1
				.split_once('}')
				.unwrap()
				.0;
			assert!(body.contains("background-color: var(--ev-fill);"), "{rule}");
			assert!(body.contains("color: var(--ev-ink);"), "{rule}");
		}
		// A task keeps that color under its ring.
		for body in LAYOUT.split(".all-day-task {").skip(1) {
			let body = body.split_once('}').unwrap().0;
			assert!(!body.contains("background"), "{body}");
		}
	}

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
		let event_rules = event_paint_rule("", "light");
		for scheme in Scheme::ALL {
			let variables = scheme_variables(scheme, Hue::default());
			for name in &used {
				let declared = format!("--{name}:");
				assert!(
					variables.contains(&declared)
						|| fixed.contains(&declared)
						|| event_rules.contains(&declared)
						|| LAYOUT.contains(&declared)
						|| CLOCK.contains(&declared),
					"{name} is not defined for {}",
					scheme.name()
				);
			}
		}
	}

	#[test]
	fn every_title_is_the_same_size() {
		let titles = [".page-title", ".modal-title", ".screen-title"];
		let sized: Vec<_> = STYLESHEET
			.split('}')
			.filter_map(|rule| rule.rsplit_once('{'))
			.filter(|(names, body)| {
				body.contains("font-size:")
					&& names
						.split([',', '\n'])
						.any(|name| titles.iter().any(|title| name.trim_end().ends_with(title)))
			})
			.collect();
		assert_eq!(sized.len(), 1, "{sized:?}");
		assert!(sized[0].1.contains("font-size: var(--title-size);"));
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
