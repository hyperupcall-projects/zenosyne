//! The practice wave also offered on Android’s block screens.

use crate::back::Back;
use dioxus::prelude::*;

use super::ScreenTime;

/// What to notice as the wave passes, a part of the way each.
const PROMPTS: [&str; 5] = [
	"Notice the urge. Where do you feel it in your body?",
	"Don't fight it. Let it rise, like a wave.",
	"Keep breathing. It is at its strongest now.",
	"Feel it begin to fall away.",
	"Almost there. Let it settle.",
];

/// Practice riding out a craving: breathe with the circle until it passes.
#[component]
pub(super) fn Practice() -> Element {
	let state = use_context::<ScreenTime>();
	let seconds = state.config.read().screen_time.urges.seconds.max(20);
	let mut duration = use_signal(|| None);
	let mut finished = use_signal(|| false);
	rsx! {
		div {
			p { class: "hint",
				"A craving rises, peaks and passes, like a wave. Take slow breaths while it passes."
			}
			if let Some(seconds) = duration() {
				Wave {
					seconds,
					on_stop: move |()| duration.set(None),
					on_finish: move |()| {
						duration.set(None);
						finished.set(true);
					},
				}
			} else {
				if finished() {
					p { class: "screen-urge-prompt", "You rode it out. The urge has passed its peak." }
				}
				button {
					class: "btn primary",
					r#type: "button",
					onclick: move |_| {
						finished.set(false);
						duration.set(Some(seconds));
					},
					if finished() { "Ride another" } else { "Ride an urge now" }
				}
			}
		}
	}
}

#[component]
fn Wave(seconds: u16, on_stop: EventHandler<()>, on_finish: EventHandler<()>) -> Element {
	let state = use_context::<ScreenTime>();
	let animations = state.config.read().appearance.animations;
	let mut elapsed = use_signal(|| 0);
	use_future(move || async move {
		for second in 1..seconds {
			tokio::time::sleep(std::time::Duration::from_secs(1)).await;
			elapsed.set(second);
		}
		tokio::time::sleep(std::time::Duration::from_secs(1)).await;
		on_finish.call(());
	});
	let value = elapsed();
	let remaining = seconds - value;
	let prompt = PROMPTS[usize::from(value) * PROMPTS.len() / usize::from(seconds)];
	rsx! {
		Back { undo: on_stop }
		div { class: "screen-urge",
			if animations {
				div { class: "screen-urge-wave", aria_hidden: "true" }
			}
			p { class: "screen-urge-prompt", aria_live: "polite", "{prompt}" }
			p { class: "hint", "{remaining / 60}:{remaining % 60:02} left" }
		}
		button { class: "btn", r#type: "button", onclick: move |_| on_stop.call(()), "Stop" }
	}
}
