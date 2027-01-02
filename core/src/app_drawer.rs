//! The app drawers: every place in the app under its picture, to scroll through or
//! search. One has them all. The other has only those that nothing in the footer
//! opens. A button opens either, as it does any [`Page`].

use crate::quick_menu::{Choice, MobileSettings, Page};

/// What the search field says while it is empty.
pub const SEARCH: &str = "Search apps";
/// What stands in place of the apps when none fits the search.
pub const NOTHING_FOUND: &str = "No app is called that.";
/// How wide each app is at the least, and how tall.
pub const TILE: (f32, f32) = (76.0, 84.0);
/// How wide an app's picture is.
pub const PICTURE: f32 = 40.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Drawer {
	/// Every app.
	All,
	/// Those that no circle, wide button or box in the footer opens.
	Unplaced,
}

/// The apps are the same in both, apart from what only one of them has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
	Desktop,
	Phone,
}

impl Drawer {
	pub const BOTH: [Self; 2] = [Self::All, Self::Unplaced];

	/// The drawer that `page` is, if it is one.
	pub fn of(page: Page) -> Option<Self> {
		Self::BOTH.into_iter().find(|drawer| drawer.page() == page)
	}

	pub fn page(self) -> Page {
		match self {
			Self::All => Page::AllApps,
			Self::Unplaced => Page::OtherApps,
		}
	}

	pub fn title(self) -> &'static str {
		self.page().name()
	}

	/// What it has on `device`, by name.
	pub fn apps(self, settings: &MobileSettings, device: Device) -> Vec<Page> {
		let mut apps: Vec<_> = Page::ALL
			.into_iter()
			.filter(|page| is_app(*page))
			.filter(|page| match device {
				Device::Desktop => page.on_desktop(),
				Device::Phone => page.on_phone(),
			})
			.filter(|page| self == Self::All || !settings.has_place(*page))
			.collect();
		apps.sort_by_key(|page| page.label().to_lowercase());
		apps
	}

	/// What to say in place of the apps when there are none for `query`.
	pub fn empty(self, query: &str) -> &'static str {
		if query.trim().is_empty() && self == Self::Unplaced {
			"Every app has a button in the navigation."
		} else {
			NOTHING_FOUND
		}
	}
}

/// Whether it is somewhere to go to, rather than a way between such places.
fn is_app(page: Page) -> bool {
	!matches!(
		page,
		Page::Toggle | Page::More | Page::AllApps | Page::OtherApps
	)
}

/// The apps that fit what was typed: those whose name begins with it, then those
/// that have it anywhere. When no name does, those of a kind called that, such as
/// "health" or "calendar".
pub fn search(apps: &[Page], query: &str) -> Vec<Page> {
	let query = query.trim().to_lowercase();
	let named = |page: &&Page| page.label().to_lowercase().contains(&query);
	let mut found: Vec<_> = apps.iter().filter(named).copied().collect();
	found.sort_by_key(|page| !page.label().to_lowercase().starts_with(&query));
	if found.is_empty() && query.chars().count() >= 3 {
		let kind = |page: &&Page| {
			let title = Choice::Open(**page).category().title().to_lowercase();
			title.split(' ').any(|word| word.starts_with(&query))
		};
		found.extend(apps.iter().filter(kind));
	}
	found
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::quick_menu::{Edit, Side, Slot, Wide};

	const DEVICES: [Device; 2] = [Device::Desktop, Device::Phone];

	#[test]
	fn the_first_drawer_has_every_app_of_its_device_by_name() {
		let settings = MobileSettings::default();
		for device in DEVICES {
			let apps = Drawer::All.apps(&settings, device);
			assert!(apps.is_sorted_by_key(|page| page.label().to_lowercase()));
			for page in Page::ALL {
				let here = match device {
					Device::Desktop => page.on_desktop(),
					Device::Phone => page.on_phone(),
				};
				assert_eq!(apps.contains(&page), here && is_app(page), "{page:?}");
			}
		}
	}

	#[test]
	fn an_app_leaves_the_second_drawer_while_anything_in_the_footer_opens_it() {
		let mut settings = MobileSettings::default();
		let travel = Choice::Open(Page::Travel);
		let has = |settings: &MobileSettings| {
			let apps = Drawer::Unplaced.apps(settings, Device::Phone);
			apps.contains(&Page::Travel)
		};
		settings.held = Slot::ALL.map(|_| Default::default());
		assert!(has(&settings));
		for edit in [
			Edit::ChooseWide(Slot::Left, Wide::Circle(travel)),
			Edit::AddBox(Slot::Left),
			Edit::Choose(
				crate::quick_menu::Place {
					side: Side::Right,
					rung: 0,
					circle: 0,
				},
				travel,
			),
		] {
			let mut settings = settings.clone();
			settings.edit(edit);
			if edit == Edit::AddBox(Slot::Left) {
				settings.edit(Edit::ChooseBox(Slot::Left, 0, travel));
			}
			assert!(!has(&settings), "{edit:?}");
			assert!(
				Drawer::All
					.apps(&settings, Device::Phone)
					.contains(&Page::Travel)
			);
		}
	}

	/// The toggle leads to both the timeline and the task lists.
	#[test]
	fn what_the_toggle_leads_to_has_a_place() {
		let mut settings = MobileSettings::default();
		settings.held = Slot::ALL.map(|_| Default::default());
		let both = [Page::Timeline, Page::Tasks];
		let has = |settings: &MobileSettings| {
			let apps = Drawer::Unplaced.apps(settings, Device::Desktop);
			both.map(|page| apps.contains(&page))
		};
		assert_eq!(has(&settings), [false, false]);
		settings.edit(Edit::ChooseWide(Slot::Middle, Wide::Add));
		assert_eq!(has(&settings), [true, true]);
	}

	#[test]
	fn searching_puts_names_that_begin_with_it_first() {
		let apps = Drawer::All.apps(&MobileSettings::default(), Device::Phone);
		assert_eq!(search(&apps, "  "), apps);
		assert_eq!(search(&apps, " NOTE "), [Page::Notes, Page::Notepad]);
		// People is in a category with travel, which has nothing to do with it here.
		assert_eq!(search(&apps, "travel"), [Page::Travel]);
		assert_eq!(search(&apps, "food"), [Page::Food]);
		assert!(search(&apps, "health").contains(&Page::Habits));
		assert!(search(&apps, "zzz").is_empty());
	}

	#[test]
	fn an_empty_drawer_says_why() {
		assert_ne!(Drawer::Unplaced.empty(" "), NOTHING_FOUND);
		assert_eq!(Drawer::Unplaced.empty("x"), NOTHING_FOUND);
		assert_eq!(Drawer::All.empty("x"), NOTHING_FOUND);
	}

	#[test]
	fn each_drawer_is_a_page_that_a_button_can_open() {
		for drawer in Drawer::BOTH {
			assert_eq!(Drawer::of(drawer.page()), Some(drawer));
			assert!(Choice::all().any(|choice| choice == Choice::Open(drawer.page())));
			assert!(drawer.page().on_desktop() && drawer.page().on_phone());
		}
		assert_eq!(Drawer::of(Page::More), None);
	}
}
