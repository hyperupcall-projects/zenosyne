//! Android's Back: the swipe from the edge of the screen, or the button.
//!
//! Whatever Back should undo puts a [`Back`] among its elements. While that is
//! on screen, one press undoes it instead of leaving the app. The newest goes
//! first, so a menu closes before the sheet it was opened from, and that
//! before the page. With nothing left to undo, Back is Android's again and
//! leaves the app as usual.

use dioxus::core::{Runtime, current_scope_id, queue_effect};
use dioxus::prelude::*;
use std::{cell::RefCell, cmp::Ordering, rc::Rc, time::Duration};

use crate::choice_sheet::ChoiceSheet;

struct Step {
	id: ScopeId,
	/// How deep it is in the page.
	height: u32,
	/// The drawing of the page it appeared in.
	drawn: u64,
	/// Whether it is the page's own, which goes after everything else.
	under: bool,
	undo: Callback<()>,
}

#[derive(Default)]
struct Stack {
	steps: Vec<Step>,
	drawn: u64,
}

/// What Back undoes, the next last.
#[derive(Clone, Default)]
pub(crate) struct Steps(Rc<RefCell<Stack>>);

impl Steps {
	/// Adds what just appeared. A sheet can open with something open inside it
	/// already, and Dioxus makes what comes later first, so what appears in the
	/// same drawing goes by depth and then by where it is written.
	fn add(&self, undo: Callback<()>, under: bool) {
		let id = current_scope_id();
		let height = Runtime::current().height(id);
		let mut stack = self.0.borrow_mut();
		let drawn = stack.drawn;
		let at = if under {
			0
		} else {
			let above = |step: &&Step| step.drawn == drawn && step.height >= height;
			stack.steps.len() - stack.steps.iter().rev().take_while(above).count()
		};
		stack.steps.insert(
			at,
			Step {
				id,
				height,
				drawn,
				under,
				undo,
			},
		);
		if stack.steps.len() == 1 {
			tell_phone(true);
		}
		let steps = self.clone();
		queue_effect(move || steps.0.borrow_mut().drawn = drawn + 1);
	}

	fn remove(&self, id: ScopeId) {
		let steps = &mut self.0.borrow_mut().steps;
		steps.retain(|step| step.id != id);
		if steps.is_empty() {
			tell_phone(false);
		}
	}

	/// Undoes the newest step, which goes away with what it was for.
	pub(crate) fn press(&self) {
		self.undo(0);
	}

	#[cfg(test)]
	pub(crate) fn is_empty(&self) -> bool {
		self.0.borrow().steps.is_empty()
	}

	/// How much is open over the page.
	fn over(&self) -> usize {
		let steps = &self.0.borrow().steps;
		steps.iter().filter(|step| !step.under).count()
	}

	/// Undoes all that is open over the page, newest first, as something else
	/// is wanted there. It asks first wherever Back would. Says whether
	/// everything went: something may be kept, or be busy saving.
	pub(crate) async fn clear(&self) -> bool {
		const LOOK: Duration = Duration::from_millis(16);
		/// How often to look for something to go before it is left there.
		const LOOKS: usize = 20;
		if self.over() > 0 {
			let _ = document::eval(LEAVE_FIELD).await;
		}
		loop {
			let before = self.over();
			if before == 0 {
				return true;
			}
			self.press();
			let (mut asked, mut looks) = (false, 0);
			loop {
				tokio::time::sleep(LOOK).await;
				match self.over().cmp(&before) {
					Ordering::Less => break,
					// The question is open now, for as long as it takes.
					Ordering::Greater => asked = true,
					Ordering::Equal if asked || looks == LOOKS => return false,
					Ordering::Equal => looks += 1,
				}
			}
		}
	}

	/// Undoes the newest step but for `skipped` of them.
	fn undo(&self, skipped: usize) {
		// Let go of the list first, as this may change it.
		let undo = {
			let steps = &self.0.borrow().steps;
			steps.iter().rev().nth(skipped).map(|step| step.undo)
		};
		if let Some(undo) = undo {
			undo.call(());
		}
	}
}

/// Something Back undoes for as long as this is on screen: put it inside the
/// sheet, menu or page that `undo` closes.
#[component]
pub(crate) fn Back(
	/// The same as the close, Cancel or back button on screen does. It may do
	/// nothing for now, as those do while something is being saved.
	undo: EventHandler<()>,
	/// Whether `undo` would throw away something that was typed or chosen. Back
	/// then asks first, as a swipe is easily made by mistake.
	#[props(default)]
	unsaved: bool,
	/// Goes after everything else there is to undo, whenever it appeared.
	#[props(default)]
	under: bool,
) -> Element {
	let mut asking = use_signal(|| false);
	let press = use_callback(move |()| {
		if unsaved {
			asking.set(true);
		} else {
			undo.call(());
		}
	});
	let steps = use_hook(|| {
		let steps = try_consume_context::<Steps>();
		if let Some(steps) = &steps {
			steps.add(press, under);
		}
		steps
	});
	use_drop(move || {
		if let Some(steps) = &steps {
			steps.remove(current_scope_id());
		}
	});
	rsx! {
		if asking() {
			ChoiceSheet {
				title: "Close without saving?",
				choices: vec!["Discard".to_owned()],
				on_choose: move |_| {
					asking.set(false);
					undo.call(());
				},
				on_cancel: move |()| asking.set(false),
			}
		}
	}
}

/// Keeps what Back undoes for everything inside, and hears the presses.
pub(crate) fn provide() {
	let steps = use_context_provider(Steps::default);
	let presses = use_coroutine(move |mut presses: UnboundedReceiver<()>| {
		let steps = steps.clone();
		async move {
			while presses.recv().await.is_ok() {
				// A field is saved when it is left, which going back would skip.
				let _ = document::eval(LEAVE_FIELD).await;
				steps.press();
			}
		}
	});
	use_hook(move || {
		let presses = presses.tx();
		let press: Press = Box::new(move || {
			let _ = presses.unbounded_send(());
		});
		*PRESS
			.lock()
			.unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(press);
	});
}

const LEAVE_FIELD: &str = "document.activeElement?.blur();";

type Press = Box<dyn Fn() + Send>;

/// Passes a press on from Android's thread.
static PRESS: std::sync::Mutex<Option<Press>> = std::sync::Mutex::new(None);

/// Says whether Back has something to undo here, or is Android's own.
#[cfg(target_os = "android")]
fn tell_phone(on: bool) {
	let request = serde_json::json!({ "on": on });
	if let Err(error) =
		zenosyne_core::android::run("dev.kofler.zenosyne.back.Back", &request, "Back")
	{
		log::warn!("{error}");
	}
}

#[cfg(not(target_os = "android"))]
fn tell_phone(_on: bool) {}

/// `Back.nativeBack`: Back was pressed while there was something to undo.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_kofler_zenosyne_back_Back_nativeBack<'local>(
	_env: ::jni::EnvUnowned<'local>,
	_back: ::jni::objects::JObject<'local>,
) {
	let press = PRESS
		.lock()
		.unwrap_or_else(|poisoned| poisoned.into_inner());
	if let Some(press) = press.as_ref() {
		press();
	}
}

/// Lets Back close what opens and closes in the page's own scripts, which
/// `scripted_menus.js` lists.
#[component]
pub(crate) fn ScriptedMenus() -> Element {
	const CLOSE: &str = "return window.__scriptedMenus?.close() ?? false;";
	let mut open = use_signal(|| false);
	use_future(move || async move {
		let mut menus = document::eval(include_str!("scripted_menus.js"));
		while let Ok(now) = menus.recv::<bool>().await {
			if *open.peek() != now {
				open.set(now);
			}
		}
	});
	let steps = try_use_context::<Steps>();
	let close = use_callback(move |()| {
		let steps = steps.clone();
		spawn(async move {
			let closed = document::eval(CLOSE).join::<bool>().await;
			open.set(false);
			if !closed.unwrap_or(false)
				&& let Some(steps) = steps
			{
				// The press was for whatever is under it. Its own step only
				// goes away once the page is drawn again.
				steps.undo(1);
			}
		});
	});
	rsx! {
		if open() {
			Back { undo: close }
		}
	}
}

#[cfg(test)]
pub(crate) mod tests;
