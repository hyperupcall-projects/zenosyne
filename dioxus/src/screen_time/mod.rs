//! Screen time (quick menu → Screen time): what the phone's apps and websites
//! took today and over the past weeks, and the rules that limit them.
//!
//! The rules are shared settings ([`zenosyne_core::screen_time`]); the
//! Android service (`android/kotlin/dev/kofler/zenosyne/screentime`) keeps
//! them and reports what it measured, see [`device`].
//!
//! - **Home**: a day's screen time by the hour and beside other days, groups against their limits,
//!   apps, websites and short videos; an app opens its own page.
//! - **Limits**: groups of apps and websites with a shared daily limit,
//!   blocking, pauses and timetables.
//! - **Statistics**: screen time trends, daily patterns, and top apps and websites.
//! - **Settings**: mindful messages, the short-video counter, grayscale, Do Not
//!   Disturb, autopilot nudges, Sip and Stretch, urge surfing and scheduled
//!   notifications.

mod charts;
pub(crate) mod device;
mod home;
mod limits;
mod nudges;
mod pickers;
mod statistics;
#[cfg(test)]
mod tests;
mod urges;

use crate::back::Back;
use chrono::NaiveDate;
use dioxus::prelude::*;
use zenosyne_core::config::Config;
use zenosyne_core::more_menu::Item;
use zenosyne_core::screen_time::Settings;
use zenosyne_core::screen_time::report::{Day, Report, Shizuku};
use zenosyne_core::theme::tab_icons::TabIcon;

use crate::day_picker::DayPicker;
use crate::editor::worker;
use crate::fitness::{moving, shapes};

pub(crate) use device::Access;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Tab {
	Home,
	Limits,
	Statistics,
	Settings,
}

impl Tab {
	const ALL: [Self; 4] = [Self::Home, Self::Limits, Self::Statistics, Self::Settings];

	fn label(self) -> &'static str {
		match self {
			Self::Home => "Today",
			Self::Limits => "Limits",
			Self::Statistics => "Statistics",
			Self::Settings => "Settings",
		}
	}

	fn icon(self) -> TabIcon {
		match self {
			Self::Home => TabIcon::Sunrise,
			Self::Limits => TabIcon::Limits,
			Self::Statistics => TabIcon::Statistics,
			Self::Settings => TabIcon::Sliders,
		}
	}
}

/// The page's state, shared with its parts.
#[derive(Clone, Copy)]
pub(crate) struct ScreenTime {
	pub config: Signal<Config>,
	pub report: Signal<Option<Report>>,
	pub tab: Signal<Tab>,
	/// The app whose own page is open.
	pub app: Signal<Option<String>>,
	/// The day picked in Today; today when none is.
	pub day: Signal<Option<NaiveDate>>,
	/// The days around a picked one that is older than the report's.
	past: Signal<Option<Past>>,
	pub error: Signal<Option<String>>,
}

/// Days read for a picked one, and which that was.
#[derive(Clone, PartialEq, Debug)]
struct Past {
	date: NaiveDate,
	days: Vec<Day>,
}

fn use_screen_time(
	config: Signal<Config>,
	report: Signal<Option<Report>>,
	tab: Signal<Tab>,
	app: Signal<Option<String>>,
) -> ScreenTime {
	let day = use_signal(|| None);
	let past = use_signal(|| None);
	let error = use_signal(|| None);
	use_context_provider(|| ScreenTime {
		config,
		report,
		tab,
		app,
		day,
		past,
		error,
	})
}

impl ScreenTime {
	/// Changes the saved settings, then hands the new plan to the phone.
	pub fn save(mut self, change: impl FnOnce(&mut Config)) {
		match zenosyne_core::config::update(|config| {
			change(config);
			config.clone()
		}) {
			Ok(saved) => {
				device::republish(&saved);
				self.config.set(saved);
				self.error.set(None);
			}
			Err(error) => self
				.error
				.set(Some(format!("Could not save screen time: {error}"))),
		}
	}

	/// Changes only the screen time rules.
	pub fn rules(self, change: impl FnOnce(&mut Settings)) {
		self.save(|config| change(&mut config.screen_time));
	}

	pub fn today(self) -> NaiveDate {
		zenosyne_core::clock::now().date_naive()
	}

	/// The day that Home shows.
	pub fn shown_day(self) -> NaiveDate {
		(self.day)().unwrap_or_else(|| self.today())
	}

	pub fn pick(mut self, date: NaiveDate) {
		self.day.set((date != self.today()).then_some(date));
	}

	/// Turns to a tab. Home is about today until another day is picked there.
	fn go(mut self, tab: Tab) {
		self.error.set(None);
		self.app.set(None);
		if tab == Tab::Home {
			self.day.set(None);
		}
		self.tab.set(tab);
	}

	/// The report with the days around the one that Home shows. `None` until
	/// there is one, and while those days are read.
	fn history(self) -> Option<Report> {
		let mut report = self.report.read().clone()?;
		if let Some((from, to)) = missing(self.shown_day(), self.today()) {
			let past = self.past.read();
			let past = past.as_ref().filter(|past| past.date == self.shown_day())?;
			let older = past
				.days
				.iter()
				.filter(|day| (from..=to).contains(&day.date))
				.cloned();
			report.days.splice(0..0, older);
		}
		Some(report)
	}

	pub fn label(self, package: &str) -> String {
		self.report.with(|report| match report {
			Some(report) => report.label(package),
			None => zenosyne_core::screen_time::report::package_label(package),
		})
	}
}

/// Keeps the phone's plan in step with the settings, whether or not the
/// page is open: a rule changed on another device arrives through sync.
#[component]
pub(crate) fn Publisher(config: Signal<Config>) -> Element {
	let plan = use_memo(move || config.with(|config| device::plan_json(config).ok()));
	use_effect(move || {
		let _ = plan();
		device::republish(&config.peek());
	});
	// Goals and dashboards read what the phone measured too, on this device
	// and the others, so today's numbers are kept fresh while the app is open.
	use_future(|| async {
		if !device::SUPPORTED {
			return;
		}
		loop {
			device::request_report();
			tokio::time::sleep(std::time::Duration::from_secs(15 * 60)).await;
		}
	});
	rsx! {}
}

#[component]
pub(crate) fn ScreenTimePage(config: Signal<Config>) -> Element {
	let report = use_signal(device::read_report);
	let tab = use_signal(|| Tab::Home);
	let app = use_signal(|| None);
	let state = use_screen_time(config, report, tab, app);
	use_report(state);
	use_past(state);
	rsx! { Shell {} }
}

/// The tab in view and the tabs along the bottom, laid out as the Food and
/// Fitness Trackers are.
#[component]
fn Shell() -> Element {
	let state = use_context::<ScreenTime>();
	let ScreenTime {
		tab, app, error, ..
	} = state;
	let tab = tab();
	// An app's own page has the app's name at its top instead.
	let opened = tab == Tab::Home && app.read().is_some();
	rsx! {
		main { class: "food-page screen-time-page", aria_label: "Screen Time",
			div { class: "food-body screen-time-body", key: "{tab.label()}-{opened}",
				if opened {
					home::AppHead {}
				} else {
					h2 { class: "food-title",
						if tab == Tab::Home {
							{shapes(Item::ScreenTime.picture(), 24)}
							"Screen Time"
						} else {
							{shapes(tab.icon().picture(), 24)}
							"{tab.label()}"
						}
					}
				}
				if tab == Tab::Home && !opened {
					DayPicker {
						day: state.shown_day(),
						today: state.today(),
						first_weekday: state.config.read().calendar.first_day_of_week,
						last: state.today(),
						on_pick: move |date| state.pick(date),
					}
				}
				if let Some(message) = error() {
					p { class: "error-text", role: "alert", "{message}" }
				}
				Setup {}
				match tab {
					Tab::Home if opened => rsx! { home::AppPage {} },
					Tab::Home => rsx! { home::Home {} },
					Tab::Limits => rsx! { limits::Limits {} },
					Tab::Statistics => rsx! { statistics::Statistics {} },
					Tab::Settings => rsx! { nudges::Nudges {} },
				}
			}
			Navigation {}
		}
	}
}

/// The tabs along the bottom. Nothing is added here, so the middle is left
/// free for the quick menu's button, which rises out of the footer below.
#[component]
fn Navigation() -> Element {
	let state = use_context::<ScreenTime>();
	rsx! {
		if (state.tab)() != Tab::Home {
			Back { undo: move |()| state.go(Tab::Home) }
		}
		nav { class: "food-nav screen-time-nav", aria_label: "Screen Time",
			for item in Tab::ALL {
				button {
					key: "{item.label()}",
					class: "food-nav-item",
					r#type: "button",
					aria_current: ((state.tab)() == item).then_some("page"),
					onclick: move |_| state.go(item),
					{moving(item.icon(), 24)}
					span { "{item.label()}" }
				}
			}
		}
	}
}

/// The days that a report lacks for what Home shows about `date`.
fn missing(date: NaiveDate, today: NaiveDate) -> Option<(NaiveDate, NaiveDate)> {
	let reported = today - device::DAYS;
	let (first, last) = home::window(date, today);
	(first < reported).then(|| (first, last.min(reported - chrono::Days::new(1))))
}

/// Reads the days around a picked one that the report no longer has.
fn use_past(state: ScreenTime) {
	let mut past = state.past;
	let mut error = state.error;
	let device = use_memo(move || {
		let report = state.report.read();
		report.as_ref().map(|report| report.device_id.clone())
	});
	use_resource(move || {
		let date = state.shown_day();
		let wanted = device().zip(missing(date, state.today()));
		async move {
			let Some((device, (from, to))) = wanted else {
				return;
			};
			match worker(move || device::days(&device, from, to)).await {
				Ok(days) => past.set(Some(Past { date, days })),
				Err(message) => {
					past.set(Some(Past {
						date,
						days: Vec::new(),
					}));
					error.set(Some(format!("Could not read that day: {message}")));
				}
			}
		}
	});
}

/// Asks the phone for a fresh report every minute while the page is open,
/// and picks up each new one within a second, including the one written on
/// coming back from a system settings page. Apps that joined groups on
/// their own are added to them.
fn use_report(state: ScreenTime) {
	let mut report = state.report;
	use_future(move || async move {
		if !device::SUPPORTED {
			return;
		}
		let mut seen = device::report_modified();
		let mut asked: Option<std::time::Instant> = None;
		loop {
			if asked.is_none_or(|at| at.elapsed() >= std::time::Duration::from_secs(60)) {
				device::request_report();
				asked = Some(std::time::Instant::now());
			}
			tokio::time::sleep(std::time::Duration::from_secs(1)).await;
			let modified = device::report_modified();
			if modified != seen {
				seen = modified;
				if let Some(fresh) = device::read_report() {
					absorb(state, &fresh);
					report.set(Some(fresh));
				}
			}
		}
	});
}

fn absorb(state: ScreenTime, report: &Report) {
	if report.caught.is_empty() {
		return;
	}
	let mut changed = state.config.peek().screen_time.clone();
	if changed.absorb_caught(&report.caught) {
		state.rules(|settings| {
			settings.absorb_caught(&report.caught);
		});
	}
}

/// What the phone still has to allow, for the rules that are on.
#[component]
fn Setup() -> Element {
	let state = use_context::<ScreenTime>();
	let config = state.config.read();
	let settings = &config.screen_time;
	let report = state.report.read();
	if !device::SUPPORTED {
		return rsx! {
			section { class: "settings-section screen-setup",
				p { class: "hint",
					"Screen time measures and limits the apps on an Android phone. The rules here are shared with it."
				}
			}
		};
	}
	let Some(report) = report.as_ref() else {
		return rsx! {
			section { class: "settings-section screen-setup",
				p { class: "hint", "Asking the phone for its screen time…" }
			}
		};
	};
	let device = &report.device;
	let rows = needs(settings, device);
	let grayscale = settings.grayscale.enabled && !device.secure_settings;
	if rows.is_empty() && !grayscale {
		return rsx! {};
	}
	rsx! {
		section { class: "settings-section screen-setup", aria_label: "Allow screen time",
			h3 { class: "settings-heading", "Allow screen time" }
			for (access, title, text) in rows {
				div { key: "{title}", class: "screen-setup-row",
					div { class: "screen-setup-text",
						strong { "{title}" }
						span { class: "hint", "{text}" }
					}
					button {
						class: "btn small primary",
						r#type: "button",
						onclick: move |_| device::open_access(access),
						"Allow"
					}
				}
			}
			if grayscale {
				pickers::GrayscaleAccess { shizuku: device.shizuku }
			}
		}
	}
}

/// What the phone still has to allow for the rules that are on: each with
/// its system page, a title and why.
pub(crate) fn needs(
	settings: &Settings,
	device: &zenosyne_core::screen_time::report::Device,
) -> Vec<(Access, &'static str, &'static str)> {
	let mut rows: Vec<(Access, &'static str, &'static str)> = Vec::new();
	if !device.accessibility {
		rows.push((
			Access::Accessibility,
			"Accessibility service",
			"Counts time in apps and on websites, blocks what you choose, counts short videos and shows nudges. Turn on “Zenosyne”.",
		));
	}
	if !device.usage_access {
		rows.push((
			Access::Usage,
			"Usage access",
			"Gives the past week's history and exact totals.",
		));
	}
	if !device.notifications {
		rows.push((
			Access::Notifications,
			"Notifications",
			"For limit warnings, nudges and focus sessions.",
		));
	}
	if settings.notifications.enabled && !device.notification_listener {
		rows.push((
			Access::Listener,
			"Notification access",
			"Scheduled notifications hold them until your delivery times.",
		));
	}
	if (settings.dnd.enabled || settings.focus.dnd) && !device.dnd_access {
		rows.push((
			Access::Dnd,
			"Do Not Disturb access",
			"Silences the phone at the times you picked.",
		));
	}
	if settings.pause_apps && device.shizuku != Shizuku::Ready {
		rows.push((
			Access::Shizuku,
			"Shizuku",
			match device.shizuku {
				Shizuku::Missing => {
					"Pausing apps so they turn gray needs the Shizuku app. Install and start it, then come back."
				}
				Shizuku::Stopped => "Start Shizuku, then allow Zenosyne to use it.",
				_ => "Allow Zenosyne to use Shizuku to pause apps.",
			},
		));
	}
	let needs_alarms = !device.exact_alarms
		&& (settings
			.groups
			.iter()
			.any(|group| group.schedule.mode != zenosyne_core::screen_time::ScheduleMode::Off)
			|| settings.dnd.enabled);
	if needs_alarms {
		rows.push((
			Access::Alarms,
			"Alarms & reminders",
			"Starts and ends schedules on the minute.",
		));
	}
	rows
}
