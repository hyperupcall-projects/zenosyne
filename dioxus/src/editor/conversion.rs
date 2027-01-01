//! Turning a task into an event, and the other way around.

use super::*;

pub(super) fn conversion_plan(
	event: &Event,
	context: &EditContext,
	unsaved: bool,
) -> Option<(ConversionKind, Result<Conversion, String>)> {
	let notes = try_use_context::<crate::notes::NotesStore>();
	let kind = Conversion::kind(event, &context.settings, &context.calendars)?;
	let plan = Conversion::plan(
		event,
		&context.settings,
		&context.calendars,
		&context.places.places,
		&context.places.event_places,
		zenosyne_core::clock::now(),
	)
	.map(|mut plan| {
		let linked = crate::notes::target_with(event, &context.settings, None)
			.zip(notes)
			.is_some_and(|(target, notes)| !notes.library.read().linked(&target).is_empty());
		plan.warn_about_editor_changes(unsaved, linked);
		plan
	});
	Some((kind, plan))
}

pub(super) fn use_conversion(
	mut busy: Signal<bool>,
	mut closing: Signal<bool>,
	mut error: Signal<Option<String>>,
	on_saved: EventHandler<()>,
	on_close: EventHandler<()>,
) -> Callback<Conversion> {
	use_callback(move |conversion: Conversion| {
		if busy() {
			return;
		}
		busy.set(true);
		error.set(None);
		spawn(async move {
			let result = worker(move || conversion.save()).await;
			busy.set(false);
			match result {
				Ok(_) => {
					on_saved.call(());
					on_close.call(());
				}
				Err(message) => {
					closing.set(false);
					error.set(Some(message));
					on_saved.call(());
				}
			}
		});
	})
}
