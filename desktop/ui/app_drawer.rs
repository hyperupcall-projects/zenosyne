//! The app drawers, over the page: every app, or only those that nothing in the
//! footer opens, under their pictures. What is typed narrows them down, and Enter
//! opens the first.

use crate::ui::button;
use iced::widget::{column, container, row, text};
use iced::{Border, Center, Element, Fill, Theme};
use zenosyne_core::app_drawer::{self as drawer, Device, Drawer};
use zenosyne_core::quick_menu::{Choice, Page};
use zenosyne_core::theme as look;

use super::controls::{self, MODAL_PADDING, MODAL_WIDTH, SCROLLBAR_GUTTER};
use super::layout::Metrics;
use super::quick_menu;
use crate::app::{Message, NavigationMessage, State};

pub(crate) const SEARCH_INPUT: &str = "app-drawer-search";
const GAP: f32 = 4.0;
/// The space a dialog leaves around itself, and what it has over the apps.
const AROUND: f32 = 16.0;
const HEAD: f32 = 90.0;

/// The apps that fit what was typed, in the order they are shown.
pub(crate) fn found(state: &State, drawer: Drawer) -> Vec<Page> {
	let apps = drawer.apps(&state.config.mobile, Device::Desktop);
	drawer::search(&apps, &state.app_search)
}

pub(super) fn view<'a>(
	state: &'a State,
	drawer: Drawer,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let close = Message::Navigation(NavigationMessage::PopupDismissed);
	let all = drawer.apps(&state.config.mobile, Device::Desktop).len();
	let found = found(state, drawer);

	let width = (metrics.size.width - 2.0 * AROUND).min(MODAL_WIDTH);
	let inner = (width - 2.0 * MODAL_PADDING - SCROLLBAR_GUTTER).max(1.0);
	let (least, tall) = drawer::TILE;
	let columns = (((inner + GAP) / (least + GAP)) as usize).max(1);
	let wide = (inner - GAP * (columns - 1) as f32) / columns as f32;
	// As tall as with every app in it, so that typing does not make it jump.
	let rows = all.div_ceil(columns).max(1) as f32;
	let room = metrics.size.height - 2.0 * (AROUND + MODAL_PADDING) - HEAD;
	let height = (rows * (tall + GAP) - GAP).min(room).max(tall);

	let head = row![
		controls::place_title(drawer.page(), drawer.title(), None, metrics),
		container(
			button(text("×").size(metrics.label() + 2.0).line_height(1.0))
				.style(controls::secondary)
				.on_press(close.clone())
		)
		.id("close-drawer"),
	]
	.align_y(Center);
	let search = (all > 0).then(|| {
		controls::text_input(drawer::SEARCH, &state.app_search)
			.id(iced::widget::Id::new(SEARCH_INPUT))
			.size(metrics.label() + 1.0)
			.on_input(|typed| Message::Navigation(NavigationMessage::AppSearched(typed)))
			.on_submit(Message::Navigation(NavigationMessage::AppSearchEntered))
	});
	let apps: Element<'a, Message> = if found.is_empty() {
		container(
			text(drawer.empty(&state.app_search))
				.size(metrics.label())
				.style(text::secondary),
		)
		.center(Fill)
		.into()
	} else {
		let rows = found.chunks(columns).map(|apps| {
			let tiles = apps.iter().map(|page| tile(state, *page, wide, tall));
			iced::widget::Row::with_children(tiles).spacing(GAP).into()
		});
		controls::scroll_pane(
			iced::widget::Column::with_children(rows)
				.width(Fill)
				.spacing(GAP),
			iced::Padding::ZERO.right(SCROLLBAR_GUTTER),
		)
		.into()
	};
	let body = column![head]
		.push(search)
		.push(container(apps).width(Fill).height(height))
		.spacing(metrics.spacing);
	controls::modal(body, close)
}

fn tile<'a>(state: &State, page: Page, wide: f32, tall: f32) -> Element<'a, Message> {
	let choice = Choice::Open(page);
	let current = quick_menu::is_current(state, choice);
	let content = column![
		quick_menu::picture(page, drawer::PICTURE),
		text(page.label()).size(12).line_height(1.1).center(),
	]
	.spacing(4)
	.align_x(Center);
	let button = button(container(content).center_x(Fill))
		.width(wide)
		.height(tall)
		.padding([8, 0])
		.style(move |theme, status| style(theme, status, current))
		.on_press_maybe(quick_menu::message(choice).map(Message::Navigation));
	container(button).id(format!("app-{}", page.slug())).into()
}

fn style(theme: &Theme, status: button::Status, current: bool) -> button::Style {
	let surface = controls::card_color(theme);
	let weak = theme.extended_palette().primary.weak;
	let (under, ink) = if current {
		(Some(weak.color), weak.text)
	} else {
		(None, surface.text)
	};
	let strength = match status {
		button::Status::Hovered => Some(look::TODAY_HOVER_TINT),
		button::Status::Pressed => Some(look::TODAY_PRESS_TINT),
		_ => None,
	};
	let tinted =
		strength.map(|strength| look::tint(under.unwrap_or(surface.color), ink, strength * 0.5));
	button::Style {
		background: tinted.or(under).map(Into::into),
		text_color: ink,
		border: Border {
			radius: controls::RADIUS_CONTROL.into(),
			..Border::default()
		},
		..Default::default()
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::app::{Popup, Screen, Sidebar, update};
	use iced::widget::Id;
	use iced::{Point, Size};
	use iced_test::Simulator;
	use zenosyne_core::quick_menu::{Edit, Slot, Wide};

	fn opened(drawer: Drawer) -> State {
		let mut state = State::blank();
		state.sidebar = Some(Sidebar {
			width: 400.0,
			side: crate::panel::Side::Left,
		});
		send(&mut state, NavigationMessage::QuickPage(drawer.page()));
		state
	}

	fn send(state: &mut State, message: NavigationMessage) {
		let _ = update(state, Message::Navigation(message));
	}

	fn simulator(state: &State, size: Size) -> Simulator<'_, Message> {
		Simulator::with_size(iced::Settings::default(), size, crate::ui::view(state))
	}

	fn press(state: &mut State, id: String) {
		let mut ui = simulator(state, Size::new(400.0, 700.0));
		ui.click(Id::from(id)).unwrap();
		for message in ui.into_messages().collect::<Vec<_>>() {
			let _ = update(state, message);
		}
	}

	#[test]
	fn a_wide_button_opens_the_drawer_and_an_app_in_it_opens_its_page() {
		let mut state = opened(Drawer::All);
		state.popup = None;
		let choice = Wide::Circle(Choice::Open(Page::AllApps));
		state
			.config
			.mobile
			.edit(Edit::ChooseWide(Slot::Left, choice));
		press(&mut state, "panel-wide-left".to_owned());
		assert_eq!(state.popup, Some(Popup::AppDrawer(Drawer::All)));
		press(&mut state, "app-brain-dump".to_owned());
		assert_eq!((state.popup, state.screen), (None, Screen::BrainDump));
	}

	/// Whatever it has, the drawer is out of the way once that is open.
	#[test]
	fn every_app_in_it_opens_and_closes_it() {
		for drawer in Drawer::BOTH {
			for page in found(&opened(drawer), drawer) {
				let mut state = opened(drawer);
				send(&mut state, NavigationMessage::QuickPage(page));
				assert_ne!(state.popup, Some(Popup::AppDrawer(drawer)), "{page:?}");
				let there = quick_menu::is_current(&state, Choice::Open(page))
					|| state.popup == Some(Popup::Clock)
					|| state.activity.open;
				assert!(there, "{page:?}");
			}
		}
	}

	#[test]
	fn its_button_closes_it_again_and_the_other_one_takes_its_place() {
		let mut state = opened(Drawer::All);
		send(&mut state, NavigationMessage::QuickPage(Page::OtherApps));
		assert_eq!(state.popup, Some(Popup::AppDrawer(Drawer::Unplaced)));
		send(&mut state, NavigationMessage::QuickPage(Page::OtherApps));
		assert_eq!(state.popup, None);
	}

	#[test]
	fn typing_narrows_it_down_and_enter_opens_the_first() {
		let mut state = opened(Drawer::All);
		// Nothing was typed, so there is nothing to open.
		send(&mut state, NavigationMessage::AppSearchEntered);
		assert_eq!(state.popup, Some(Popup::AppDrawer(Drawer::All)));
		let mut ui = simulator(&state, Size::new(400.0, 700.0));
		ui.click(Id::new(SEARCH_INPUT)).unwrap();
		ui.typewrite("t");
		let typed: Vec<_> = ui.into_messages().collect();
		for message in typed {
			let _ = update(&mut state, message);
		}
		assert_eq!(state.app_search, "t");
		send(&mut state, NavigationMessage::AppSearched("trav".into()));
		assert_eq!(found(&state, Drawer::All), [Page::Travel]);
		let mut ui = simulator(&state, Size::new(400.0, 700.0));
		assert!(ui.find(Id::new("app-travel")).is_ok());
		assert!(ui.find(Id::new("app-notes")).is_err());
		drop(ui);
		send(&mut state, NavigationMessage::AppSearchEntered);
		assert_eq!((state.popup, state.screen), (None, Screen::Travel));
		// The next time it starts with everything again.
		send(&mut state, NavigationMessage::QuickPage(Page::AllApps));
		assert!(state.app_search.is_empty());
	}

	#[test]
	fn what_nothing_fits_says_so() {
		let mut state = opened(Drawer::All);
		send(&mut state, NavigationMessage::AppSearched("zzz".into()));
		let mut ui = simulator(&state, Size::new(400.0, 700.0));
		assert!(ui.find(drawer::NOTHING_FOUND).is_ok());
	}

	#[test]
	fn every_app_fits_beside_the_others_in_a_narrow_panel() {
		for width in [280.0, 400.0, 700.0] {
			let state = opened(Drawer::All);
			let mut ui = simulator(&state, Size::new(width, 900.0));
			let mut before = Point::ORIGIN;
			for page in found(&state, Drawer::All) {
				let id = Id::from(format!("app-{}", page.slug()));
				let tile = ui.find(id).expect(page.label()).bounds();
				assert!(tile.x >= 0.0 && tile.x + tile.width <= width, "{page:?}");
				let after = tile.y > before.y || (tile.y == before.y && tile.x > before.x);
				assert!(after, "{page:?}");
				before = tile.position();
			}
		}
	}

	/// Writes the drawers as images to `ZENOSYNE_DRAWER_PREVIEW`, to look over.
	#[test]
	fn app_drawer_preview() {
		let Some(folder) = std::env::var_os("ZENOSYNE_DRAWER_PREVIEW") else {
			return;
		};
		crate::fonts::install();
		for (name, drawer, typed, width) in [
			("all", Drawer::All, "", 400.0),
			("other", Drawer::Unplaced, "", 400.0),
			("found", Drawer::All, "note", 400.0),
			("narrow", Drawer::All, "", 280.0),
		] {
			for scheme in ["Light", "Dark"] {
				let mut state = opened(drawer);
				let all = Wide::Circle(Choice::Open(Page::AllApps));
				let other = Wide::Circle(Choice::Open(Page::OtherApps));
				for (slot, wide) in [(Slot::Left, all), (Slot::Right, other)] {
					state.config.mobile.edit(Edit::ChooseWide(slot, wide));
				}
				state.app_search = typed.to_owned();
				let theme = crate::theme::Catalog::built_in()
					.resolve(scheme)
					.theme
					.clone();
				let mut ui = simulator(&state, Size::new(width, 700.0));
				let path = std::path::Path::new(&folder).join(format!("drawer-{name}-{scheme}"));
				ui.snapshot(&theme).unwrap().matches_image(path).unwrap();
			}
		}
	}
}
