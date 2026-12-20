//! Staged clipboard inputs, read only when the user submits them.
use super::{Settings, events::Found, image, text};
use anyhow::{Context, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{fmt, io::Read, path::Path, sync::Arc};

pub const MAX_BYTES: usize = 20 * 1024 * 1024;
pub const EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp", "txt", "csv", "md", "ics"];
pub const FORMATS: &str = "PNG, JPEG, WebP, TXT, CSV, Markdown or ICS";

#[derive(Clone)]
pub struct Attachment {
	pub name: String,
	bytes: Arc<[u8]>,
	mime: Option<&'static str>,
}

impl fmt::Debug for Attachment {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.debug_struct("Attachment")
			.field("name", &self.name)
			.field("size", &self.bytes.len())
			.field("mime", &self.mime)
			.finish()
	}
}

impl Attachment {
	pub fn new(name: String, bytes: Vec<u8>) -> anyhow::Result<Self> {
		ensure!(
			!bytes.is_empty() && bytes.len() <= MAX_BYTES,
			"File must be between 1 byte and 20 MB"
		);
		let mime = image::mime(&bytes);
		if mime.is_none() {
			let extension = Path::new(&name)
				.extension()
				.and_then(|ext| ext.to_str())
				.unwrap_or_default();
			ensure!(
				matches!(
					extension.to_ascii_lowercase().as_str(),
					"txt" | "csv" | "md" | "ics"
				),
				"Supported files are {FORMATS}"
			);
			let input = std::str::from_utf8(&bytes)
				.context("File must contain UTF-8 text")?
				.trim();
			ensure!(
				!input.is_empty() && input.chars().count() <= text::MAX_CHARS,
				"Text file must contain between 1 and {} characters",
				text::MAX_CHARS
			);
		}
		Ok(Self {
			name,
			bytes: bytes.into(),
			mime,
		})
	}

	pub fn from_path(path: &Path) -> anyhow::Result<Self> {
		let name = path
			.file_name()
			.context("Missing file name")?
			.to_string_lossy()
			.into_owned();
		Self::read(name, std::fs::File::open(path)?)
	}

	pub fn read(name: String, reader: impl Read) -> anyhow::Result<Self> {
		let mut bytes = Vec::new();
		reader.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes)?;
		Self::new(name, bytes)
	}

	pub fn image(&self) -> Option<&[u8]> {
		self.mime.map(|_| self.bytes.as_ref())
	}

	pub fn image_preview(&self) -> Option<String> {
		self.mime
			.map(|mime| format!("data:{mime};base64,{}", STANDARD.encode(&self.bytes)))
	}
}

pub fn extract(
	input: &str,
	attachments: &[Attachment],
	settings: &Settings,
) -> anyhow::Result<Vec<Found>> {
	let mut found = Vec::new();
	if !input.trim().is_empty() {
		found.extend(text::extract(input, settings)?);
	}
	for attachment in attachments {
		let result = if let Some(bytes) = attachment.image() {
			image::extract(bytes, settings)
		} else {
			text::extract(std::str::from_utf8(&attachment.bytes)?, settings)
		};
		found.extend(result.with_context(|| format!("Could not read {}", attachment.name))?);
	}
	Ok(found)
}
