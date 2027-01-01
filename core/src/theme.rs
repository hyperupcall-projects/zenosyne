//! The look both apps share: the palettes, and the radii, shadows and fixed
//! colors drawn on top of them.
//!
//! The iced app turns these into widget styles and the Dioxus app turns them
//! into CSS variables, so a change here reaches both.

pub mod all_day_icons;
pub mod calendar;
pub mod calendar_page;
pub mod clock_icon;
pub mod life_tree;
pub mod palettes;
pub mod plan_layout;
pub mod priority;
pub mod settings_sliders;
pub mod tab_icons;
pub mod task_icons;

use iced_core::Color;
use iced_core::theme::Palette;
use iced_core::theme::palette::Extended;

/// One of the four selectable color schemes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
	Light,
	LightHighContrast,
	Dark,
	DarkHighContrast,
}

impl Scheme {
	/// In the order the theme pickers offer them.
	pub const ALL: [Self; 4] = [
		Self::Light,
		Self::LightHighContrast,
		Self::Dark,
		Self::DarkHighContrast,
	];

	pub fn name(self) -> &'static str {
		match self {
			Self::Light => "Light",
			Self::LightHighContrast => "Light high contrast",
			Self::Dark => "Dark",
			Self::DarkHighContrast => "Dark high contrast",
		}
	}

	pub fn palette(self) -> Palette {
		match self {
			Self::Light => palettes::LIGHT,
			Self::LightHighContrast => palettes::LIGHT_HIGH_CONTRAST,
			Self::Dark => palettes::DARK,
			Self::DarkHighContrast => palettes::DARK_HIGH_CONTRAST,
		}
	}

	/// Every surface, border and accent of the scheme.
	pub fn extended(self) -> Extended {
		let palette = self.palette();
		match self {
			Self::Light => palettes::calm_extended(
				palette,
				palettes::LIGHT_SURFACES,
				Color::from_rgb8(0x76, 0x71, 0x6A),
			),
			Self::Dark => palettes::calm_extended(
				palette,
				palettes::DARK_SURFACES,
				Color::from_rgb8(0xA3, 0x9E, 0x95),
			),
			Self::LightHighContrast => palettes::high_contrast_extended(
				palette,
				palettes::LIGHT_HIGH_CONTRAST_SURFACES,
				Self::Light.extended().primary,
			),
			Self::DarkHighContrast => palettes::high_contrast_extended(
				palette,
				palettes::DARK_HIGH_CONTRAST_SURFACES,
				Self::Dark.extended().primary,
			),
		}
	}
}

// Corner radii shared by every surface, chosen by what the thing is. Inside
// another rounded shape, take the space between the two off the outer one, so
// that the curves stay parallel. `tests/corners_and_shadows.rs` holds both apps
// to these.

/// A card, dialog or menu.
pub const RADIUS_CARD: f32 = 8.0;
/// An item in a list, or a tile.
pub const RADIUS_ROW: f32 = 7.0;
/// A button, field or dropdown.
pub const RADIUS_CONTROL: f32 = 6.0;
/// A badge, or a block or button in a tight spot.
pub const RADIUS_SMALL: f32 = 4.0;
/// A dab of color, a highlight or a thin bar.
pub const RADIUS_MARK: f32 = 3.0;
/// Fully round: a pill, dot, swatch or checkbox.
pub const RADIUS_ROUND: f32 = 999.0;

/// A soft black shadow.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Elevation {
	pub alpha: f32,
	pub y: f32,
	pub blur: f32,
}

impl Elevation {
	/// The shadow's color, deepened on dark themes where it would otherwise vanish.
	pub fn color(self, is_dark: bool) -> Color {
		let depth = if is_dark { 3.0 } else { 1.0 };
		Color::BLACK.scale_alpha((self.alpha * depth).min(0.6))
	}

	/// The same shadow for a renderer that blends in linear light, as the
	/// desktop's does. Black laid over a surface that way darkens it far less
	/// than the web view's blending would, so it takes more of it to look alike.
	pub fn linear_color(self, is_dark: bool) -> Color {
		let color = self.color(is_dark);
		Color {
			a: 1.0 - (1.0 - color.a).powf(2.2),
			..color
		}
	}

	/// Cast up rather than down, as by a bar at the foot of the screen.
	pub const fn upward(self) -> Self {
		Self { y: -self.y, ..self }
	}
}

const fn elevation(alpha: f32, y: f32, blur: f32) -> Elevation {
	Elevation { alpha, y, blur }
}

// How far things stand off the page, from the lowest up. What casts a shadow
// may rise under the pointer. What lies flat in a card fills in where it is, or
// it would cover the edges around it.

/// The navigation entry whose page is on show, pressed in beside the others.
pub const NAV_ACTIVE: Elevation = elevation(0.12, 1.0, 2.5);
/// A button at rest, under the pointer, and held down.
pub const BUTTON: Elevation = elevation(0.18, 1.5, 4.0);
pub const BUTTON_HOVERED: Elevation = elevation(0.24, 3.0, 9.0);
pub const BUTTON_PRESSED: Elevation = elevation(0.12, 0.0, 2.0);
/// One item inside a card or list, and one that can be pressed while the
/// pointer is over it.
pub const ROW: Elevation = elevation(0.18, 2.0, 7.0);
pub const ROW_HOVERED: Elevation = elevation(0.24, 4.0, 13.0);
/// A section or list card.
pub const CARD: Elevation = elevation(0.2, 3.0, 12.0);
/// A card on a tracker's page (Habits, Food, Cardio, Screen Time). These pages
/// are full of cards, so each keeps a dark, tight shadow close to its edge.
pub const TRACKER_CARD: Elevation = elevation(0.24, 1.5, 5.0);
/// The day view's header band, lifted over the grid beneath it. Both apps
/// draw it as a fade down from the band's lower edge, `y + blur` tall.
pub const DAY_HEADER: Elevation = elevation(0.14, 2.0, 5.0);
/// The bars along the top and the foot of the window, over the page between
/// them. The one at the foot casts it [`upward`](Elevation::upward).
pub const BAR: Elevation = elevation(0.16, 2.0, 8.0);
/// A round button standing out of the bar at the foot.
pub const ROUND: Elevation = elevation(0.32, 2.5, 7.0);
/// A dropdown's list.
pub const MENU: Elevation = elevation(0.26, 6.0, 18.0);
/// Floating dialogs: the same card, lifted well off the page.
pub const FLOATING: Elevation = elevation(0.32, 10.0, 28.0);
/// A question lifted over a dimmed page.
pub const QUESTION: Elevation = elevation(0.44, 11.0, 28.0);

/// How far a filled button darkens toward black for its border, when
/// hovered, and when pressed.
pub const FILLED_EDGE_SHADE: f32 = 0.14;
pub const FILLED_HOVER_SHADE: f32 = 0.08;
pub const FILLED_PRESS_SHADE: f32 = 0.16;

/// A color pulled toward black, the way a filled button darkens.
pub fn shade(color: Color, by: f32) -> Color {
	iced_core::theme::palette::mix(color, Color::BLACK, by)
}

/// How much of the accent tints a surface that marks today.
pub const TODAY_TINT: f32 = 0.15;
pub const TODAY_HOVER_TINT: f32 = 0.22;
pub const TODAY_PRESS_TINT: f32 = 0.30;

/// A surface pulled toward `accent`, for a very light accent fill.
pub fn tint(surface: Color, accent: Color, by: f32) -> Color {
	iced_core::theme::palette::mix(surface, accent, by)
}

/// The dim sheet behind a dialog.
pub const SCRIM: Color = Color::from_rgba(0.0, 0.0, 0.0, 0.3);

/// The deeper dim behind a question that has to be answered before anything
/// else, and behind the boxes of a held button, as the share of the page's brightness it takes. A dark page needs
/// more of it: black over nearly black hardly shows.
pub fn question_scrim(is_dark: bool) -> Color {
	Color::BLACK.scale_alpha(if is_dark { 0.55 } else { 0.3 })
}

/// The width of a day grid's hour labels, beside the grid.
pub const GUTTER: f32 = 40.0;

/// The geometry of an event on a day grid. Colors of the events themselves
/// are in [`crate::calendar::colors`].
pub const EVENT_RADIUS: f32 = 5.0;
/// The space between events side by side.
pub const EVENT_GAP: f32 = 2.0;
/// The name of every page, popup and screen, in both apps.
pub const TITLE_SIZE: f32 = 21.0;

/// The space inside a block on the left of its text.
pub const BLOCK_PADDING: f32 = 6.0;
/// The space inside a block on the right of its text.
pub const BLOCK_PADDING_RIGHT: f32 = 4.0;
/// The space inside a block above its first line.
pub const BLOCK_TOP: f32 = 3.0;
/// The share of a time block taken by its label, beside its actions.
pub const TIME_BLOCK_LABEL_SHARE: f32 = 0.6;
/// The margin around a button drawn on an event, shrunk in tight spaces.
pub const BLOCK_ACTION_INSET: f32 = 3.0;
/// The corner radius of a button drawn on an event.
pub const BLOCK_ACTION_RADIUS: f32 = 3.0;
/// The widest a habit event's Record button gets. Habit events span their whole
/// column, where a share of the width would make it far larger than its label.
pub const HABIT_RECORD_WIDTH: f32 = 56.0;
/// The widest a night's Start/Finish sleep button gets.
pub const SLEEP_TIMER_WIDTH: f32 = 72.0;
pub const NEEDLE_RADIUS: f32 = 5.5;
/// The shortest a travel box is drawn, however short the trip: tall enough
/// for its rounded corners to show. Taller ones are as tall as the trip.
pub const TRAVEL_MIN_HEIGHT: f32 = 6.0;
/// The shortest a travel box that shows its words: shorter ones are left
/// blank. A trip whose time isn't known yet is drawn this tall, so its words
/// still show.
pub const TRAVEL_LABEL_HEIGHT: f32 = 16.0;

/// The hour lines across a day grid.
pub const HOUR_LINE: Color = Color::from_rgba(
	0x8A as f32 / 255.0,
	0x85 as f32 / 255.0,
	0x7C as f32 / 255.0,
	0.28,
);
/// The edge of an event, and of a travel box.
pub const EVENT_EDGE: Color = Color::from_rgba(0.0, 0.0, 0.0, 0.28);
pub const TRAVEL_EDGE: Color = Color::from_rgba(0.0, 0.0, 0.0, 0.45);
/// The border around anything whose change is still on its way to the cloud
/// (Google Calendar, Tasks, Contacts, …). A mid grey, so it reads as neither
/// confirmed nor failed, on either canvas.
pub const PENDING_BORDER: Color = Color::from_rgb8(0x80, 0x80, 0x80);
/// An event chip's shadow.
pub const EVENT_CHIP: Elevation = elevation(0.18, 1.0, 3.0);
/// Faint offset copies stand in for an event's shadow on the desktop's grid.
pub const EVENT_DROPS: [(f32, f32); 3] = [(1.0, 0.16), (2.0, 0.10), (3.0, 0.05)];
/// A time block's action buttons, over the block's own color.
pub const BLOCK_ACTION: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.27);

/// A translucent `overlay` laid over an opaque `base`, as one opaque color.
///
/// The desktop's renderer blends in linear light, which leaves a translucent
/// edge, fill or text lighter on a light color and brighter on a dark one
/// than blending the sRGB values would. The phone's web view blends in sRGB,
/// so it is handed what the desktop ends up drawing instead.
pub fn over(base: Color, overlay: Color) -> Color {
	let [r, g, b, _] = base.into_linear();
	let [top_r, top_g, top_b, alpha] = overlay.into_linear();
	let blend = |under: f32, top: f32| under + (top - under) * alpha;
	Color::from_linear_rgba(blend(r, top_r), blend(g, top_g), blend(b, top_b), base.a)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn high_contrast_keeps_the_everyday_primary() {
		assert_eq!(
			Scheme::LightHighContrast.palette().primary,
			Scheme::Light.palette().primary
		);
		assert_eq!(
			Scheme::LightHighContrast.extended().primary,
			Scheme::Light.extended().primary
		);
		assert_eq!(
			Scheme::DarkHighContrast.palette().primary,
			Scheme::Dark.palette().primary
		);
		assert_eq!(
			Scheme::DarkHighContrast.extended().primary,
			Scheme::Dark.extended().primary
		);
	}

	#[test]
	fn only_the_dark_schemes_are_dark() {
		for scheme in Scheme::ALL {
			let dark = matches!(scheme, Scheme::Dark | Scheme::DarkHighContrast);
			assert_eq!(scheme.extended().is_dark, dark, "{}", scheme.name());
		}
	}

	#[test]
	fn a_shadow_deepens_on_dark_themes_up_to_a_limit() {
		assert_eq!(CARD.color(false).a, 0.2);
		assert!((CARD.color(true).a - 0.6).abs() < 1e-6);
		assert_eq!(elevation(0.5, 0.0, 0.0).color(true).a, 0.6);
	}

	#[test]
	fn a_shadow_darkens_a_surface_as_much_on_the_desktop_as_on_the_phone() {
		for scheme in Scheme::ALL {
			let surface = scheme.extended().background.base.color;
			let is_dark = scheme.extended().is_dark;
			for shadow in [BUTTON, ROW, CARD, MENU, FLOATING] {
				let phone = surface.g * (1.0 - shadow.color(is_dark).a);
				let desktop = over(surface, shadow.linear_color(is_dark)).g;
				assert!(
					(phone - desktop).abs() < 0.03,
					"{} {shadow:?}: {phone} is not {desktop}",
					scheme.name()
				);
			}
		}
	}

	#[test]
	fn what_is_higher_up_casts_a_wider_shadow() {
		let rising = [BUTTON_PRESSED, BUTTON, ROW, CARD, MENU, FLOATING];
		for pair in rising.windows(2) {
			assert!(pair[0].blur < pair[1].blur && pair[0].y <= pair[1].y);
		}
		// A tracker's card stays close to the page, under a darker shadow.
		assert!(BUTTON.blur < TRACKER_CARD.blur && TRACKER_CARD.blur < CARD.blur);
		assert!(TRACKER_CARD.alpha > CARD.alpha);
		assert!(BUTTON.blur < BUTTON_HOVERED.blur && ROW.blur < ROW_HOVERED.blur);
		assert_eq!(BAR.upward().y, -BAR.y);
	}

	#[test]
	fn an_overlay_is_blended_in_linear_light_like_the_desktop_draws_it() {
		let yellow = Color::from_rgb8(251, 215, 91);
		let rgb = |color: Color| {
			let [r, g, b, a] = color.into_rgba8();
			(r, g, b, a)
		};
		// What the desktop draws for a time block's buttons and edge.
		assert_eq!(rgb(over(yellow, BLOCK_ACTION)), (252, 227, 159, 255));
		assert_eq!(rgb(over(yellow, EVENT_EDGE)), (217, 186, 78, 255));
		assert_eq!(rgb(over(yellow, Color::TRANSPARENT)), (251, 215, 91, 255));
		assert_eq!(rgb(over(yellow, Color::BLACK)), (0, 0, 0, 255));
	}
}
