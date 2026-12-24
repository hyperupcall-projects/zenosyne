//! Labels and sizing shared by the native and webview timeline controls.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
	Task { completed: bool },
	Habit { completed: bool },
	TimeBlock,
	Event,
	Sleep,
}

pub const HEIGHT: f32 = 22.0;
pub const MENU_WIDTH: f32 = 22.0;
pub const INSET: f32 = 2.0;
pub const PRIMARY_MIN_WIDTH: f32 = 128.0;
pub const TEXT_SIZE: f32 = 11.0;
pub const TEXT_WEIGHT: u16 = 500;
pub const PADDING: f32 = 4.0;
pub const GLYPH_SIZE: f32 = 10.0;
pub const GLYPH_GAP: f32 = 3.0;
pub const CHECK_PATH: &str = "M4 12 L9 17 L20 6";
pub const EDIT_PATH: &str = "M4 20 L5 16 L16.5 4.5 L19.5 7.5 L8 19 Z M14.5 6.5 L17.5 9.5";

impl Kind {
	pub fn is_task(self) -> bool {
		matches!(self, Self::Task { .. })
	}

	pub fn shows_check(self) -> bool {
		matches!(
			self,
			Self::Task { completed: true } | Self::Habit { completed: true }
		)
	}

	pub fn primary(self) -> Option<&'static str> {
		match self {
			Self::Task { .. } => Some("Done"),
			Self::Habit { completed: false } => Some("Execute"),
			Self::Habit { completed: true } => Some("Executed"),
			Self::TimeBlock => Some("Focus"),
			Self::Event => None,
			Self::Sleep => Some("Record"),
		}
	}

	pub fn primary_width(self) -> f32 {
		self.primary().map_or(0.0, |label| {
			// Task controls keep their width when a toggle updates optimistically.
			let glyph = if self.is_task() || self.shows_check() {
				GLYPH_SIZE + GLYPH_GAP
			} else {
				0.0
			};
			(crate::fonts::text_width(label, TEXT_SIZE, TEXT_WEIGHT) + 2.0 * PADDING + glyph).ceil()
		})
	}

	pub fn show_primary(self, width: f32) -> bool {
		self.primary().is_some() && width >= PRIMARY_MIN_WIDTH
	}

	pub fn controls_width(self, width: f32) -> f32 {
		let primary = if self.show_primary(width) {
			self.primary_width()
		} else {
			0.0
		};
		(primary + MENU_WIDTH + INSET * 2.0).min(width.max(0.0))
	}
}
