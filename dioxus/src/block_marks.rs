//! The small icons in the corner of an event that say what it holds.

use super::*;

/// The glyph before a title, saying what kind of event it is, drawn as the
/// desktop draws it.
pub(crate) fn glyph_icon(glyph: zenosyne_core::marks::Glyph) -> Element {
	rsx! {
		svg {
			class: "event-glyph",
			"data-glyph": glyph.name(),
			view_box: "0 0 24 24",
			fill: "none",
			stroke: "currentColor",
			stroke_width: "{zenosyne_core::marks::GLYPH_STROKE}",
			stroke_linecap: "round",
			stroke_linejoin: "round",
			"aria-hidden": "true",
			"focusable": "false",
			if let Some(filled) = glyph.filled() {
				path { d: filled, fill: "currentColor" }
			}
			path { d: glyph.path() }
		}
	}
}

/// One of the icons along the bottom of an event, which opens what it marks:
/// the note over the calendar, or the location on the chosen map. Its touch
/// area reaches past the icon, as the icon alone is too small for a finger.
pub(crate) fn mark_button(mark: zenosyne_core::marks::Mark, marked: &BlockMarks) -> Element {
	use zenosyne_core::marks::Mark;
	let (label, note, url) = match mark {
		Mark::Note => ("Open note", marked.note.clone(), None),
		Mark::Location => ("Open location", None, marked.location.clone()),
	};
	// The grid draws outside the app too, for the widget, where there is no
	// note to open.
	let opening = try_consume_context::<notes::NoteOpening>();
	rsx! {
		span {
			class: "event-mark-hit",
			role: "button",
			"aria-label": label,
			title: label,
			onclick: move |event| {
				event.stop_propagation();
				event.prevent_default();
				if let (Some(id), Some(notes::NoteOpening(mut opening))) = (note.clone(), opening) {
					opening.set(Some(id));
				}
				if let Some(url) = url.clone() {
					notes::open_link(url);
				}
			},
			{mark_icon(mark)}
		}
	}
}

/// The drawing of one of the icons along the bottom of an event.
fn mark_icon(mark: zenosyne_core::marks::Mark) -> Element {
	rsx! {
		svg {
			class: "event-mark",
			"data-mark": mark.name(),
			view_box: "0 0 24 24",
			fill: "none",
			stroke: "currentColor",
			stroke_width: "2",
			stroke_linecap: "round",
			stroke_linejoin: "round",
			"aria-hidden": "true",
			"focusable": "false",
			path { d: mark.path() }
		}
	}
}

/// Where the grid finds what an event's bottom-left icons show: the notes
/// connected to it and the places tasks are given.
#[derive(Clone, Copy)]
pub(crate) struct Marks<'a> {
	pub notes: &'a zenosyne_core::notes::Library,
	/// The habits whose notes show on their events.
	pub habits: &'a zenosyne_core::habits::Library,
	/// The saved places, and the map a location opens on.
	pub travel: &'a zenosyne_core::places::PlaceSettings,
}

impl Marks<'_> {
	/// The note icon and location pin an event shows, and what they open.
	/// Hidden details hide both.
	pub(crate) fn of(
		&self,
		event: &Event,
		settings: &CalendarSettings,
		search: &Search,
	) -> BlockMarks {
		if search.hides_details(event) {
			return BlockMarks::default();
		}
		BlockMarks {
			note: notes::newest_note(self.notes, event, settings, self.habits),
			location: self.travel.location_url(event),
		}
	}
}

/// The icons in an event's bottom-left corner, and what pressing each opens.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct BlockMarks {
	/// The most recently changed note connected to the event.
	pub note: Option<String>,
	/// Where the event happens, as a page of the chosen map, or the link its
	/// location already is.
	pub location: Option<String>,
}

impl BlockMarks {
	/// Whether it shows the note icon and the location pin.
	pub(crate) fn shown(&self) -> (bool, bool) {
		(self.note.is_some(), self.location.is_some())
	}

	pub(crate) fn any(&self) -> bool {
		self.note.is_some() || self.location.is_some()
	}

	/// The icons, in the order they are drawn from the corner.
	pub(crate) fn marks(&self) -> impl Iterator<Item = zenosyne_core::marks::Mark> {
		let (note, location) = self.shown();
		zenosyne_core::marks::marks(note, location)
	}
}
