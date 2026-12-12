//! Labels and sizing shared by the native and webview timeline controls.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
	Task,
	Habit,
	TimeBlock,
	Event,
	Sleep,
}

pub const HEIGHT: f32 = 22.0;
pub const MENU_WIDTH: f32 = 22.0;
pub const INSET: f32 = 2.0;
pub const PRIMARY_MIN_WIDTH: f32 = 128.0;

impl Kind {
	pub fn primary(self) -> Option<&'static str> {
		match self {
			Self::Task => Some("Done"),
			Self::Habit => Some("Execute"),
			Self::TimeBlock => Some("Focus"),
			Self::Event => None,
			Self::Sleep => Some("Record"),
		}
	}

	pub fn primary_width(self) -> f32 {
		self.primary().map_or(0.0, |label| {
			crate::fonts::text_width(label, 10.0, 400) + 12.0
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
