//! Screen time (More → Screen time): what the phone's apps and websites
//! took today and over the past weeks, and the rules that limit them.
//!
//! The rules are shared settings ([`zenosyne_core::screen_time`]); the
//! Android service (`android/kotlin/dev/kofler/zenosyne/screentime`) keeps
//! them and reports what it measured, see [`device`].
//!
//! - **Today**: screen time by day and hour, groups against their limits,
//!   apps, websites and short videos; an app opens its own page.
//! - **Limits**: groups of apps and websites with a shared daily limit,
//!   blocking, pauses and timetables.
//! - **Focus**: focus sessions and how they went.
//! - **Settings**: mindful messages, the short-video counter, grayscale, Do Not
//!   Disturb, autopilot nudges, Sip and Stretch, urge surfing and scheduled
//!   notifications.

mod charts;
pub(crate) mod device;
mod focus;
mod limits;
mod nudges;
mod pickers;
#[cfg(test)]
mod tests;
mod today;

use chrono::NaiveDate;
use dioxus::prelude::*;
use zenosyne_core::config::Config;
use zenosyne_core::more_menu::Item;
use zenosyne_core::screen_time::Settings;
use zenosyne_core::screen_time::report::{Report, Shizuku};
use zenosyne_core::theme::tab_icons::TabIcon;

use crate::fitness::{moving, shapes};

pub(crate) use device::Access;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Tab {
	Today,
	Limits,
	Focus,
	Settings,
}

impl Tab {
	const ALL: [Self; 4] = [Self::Today, Self::Limits, Self::Focus, Self::Settings];

	fn label(self) -> &'static str {
		match self {
			Self::Today => "Today",
			Self::Limits => "Limits",
			Self::Focus => "Focus",
			Self::Settings => "Settings",
		}
	}

	fn icon(self) -> TabIcon {
		match self {
			Self::Today => TabIcon::Today,
			Self::Limits => TabIcon::Limits,
			Self::Focus => TabIcon::Focus,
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
	/// The day picked on the charts; today when none is.
	pub day: Signal<Option<NaiveDate>>,
	pub error: Signal<Option<String>>,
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
	let tab = use_signal(|| Tab::Today);
	let app = use_signal(|| None);
	let day = use_signal(|| None);
	let error = use_signal(|| None);
	let state = use_context_provider(|| ScreenTime {
		config,
		report,
		tab,
		app,
		day,
		error,
	});
	use_report(state);
	rsx! { Shell {} }
}

/// The tab in view and the tabs along the bottom, laid out as the Food and
/// Fitness Trackers are.
#[component]
fn Shell() -> Element {
	let ScreenTime {
		tab, app, error, ..
	} = use_context::<ScreenTime>();
	let tab = tab();
	// An app's own page has the app's name at its top instead.
	let opened = tab == Tab::Today && app.read().is_some();
	rsx! {
		main { class: "food-page screen-time-page", aria_label: "Screen Time",
			div { class: "food-body screen-time-body", key: "{tab.label()}-{opened}",
				if opened {
					today::AppHead {}
				} else {
					h2 { class: "food-title",
						if tab == Tab::Today {
							{shapes(Item::ScreenTime.picture(), 24)}
							"Screen Time"
						} else {
							{shapes(tab.icon().picture(), 24)}
							"{tab.label()}"
						}
					}
				}
				if let Some(message) = error() {
					p { class: "error-text", role: "alert", "{message}" }
				}
				Setup {}
				match tab {
					Tab::Today if opened => rsx! { today::AppPage {} },
					Tab::Today => rsx! { today::Today {} },
					Tab::Limits => rsx! { limits::Limits {} },
					Tab::Focus => rsx! { focus::Focus {} },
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
	let ScreenTime {
		mut tab,
		mut app,
		mut error,
		..
	} = use_context::<ScreenTime>();
	rsx! {
		nav { class: "food-nav screen-time-nav", aria_label: "Screen Time",
			for item in Tab::ALL {
				button {
					key: "{item.label()}",
					class: "food-nav-item",
					r#type: "button",
					aria_current: (tab() == item).then_some("page"),
					onclick: move |_| {
						error.set(None);
						app.set(None);
						tab.set(item);
					},
					{moving(item.icon(), 24)}
					span { "{item.label()}" }
				}
			}
		}
	}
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
