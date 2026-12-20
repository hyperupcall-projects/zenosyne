//! Shared model settings and validated AI input contracts for both apps.
use serde::{Deserialize, Serialize};
pub mod clipboard;
pub mod events;
pub mod image;
pub mod text;
pub mod voice;

/// How an item being created is taken in: typed in by hand, or read by a
/// model from a recording, text or a picture.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Capture {
	#[default]
	Manual,
	Voice,
	Text,
	Picture,
	Upload,
}

impl Capture {
	/// The ways a recording, text or picture is read in.
	pub const MULTIMEDIA: [Capture; 4] = [
		Capture::Voice,
		Capture::Picture,
		Capture::Text,
		Capture::Upload,
	];

	pub fn label(self) -> &'static str {
		match self {
			Capture::Manual => crate::footer::MANUAL_TIP,
			Capture::Voice => "Record voice",
			Capture::Text => "Read text, screenshot, or file",
			Capture::Picture => "Take picture",
			Capture::Upload => "Upload file or screenshot",
		}
	}

	/// Whether its items are events read from a text or picture, reviewed one
	/// at a time from a list.
	pub fn reads_events(self) -> bool {
		matches!(self, Capture::Text | Capture::Picture | Capture::Upload)
	}
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VoiceProvider {
	#[default]
	Whisper,
	Ollama,
	OpenRouter,
}

impl VoiceProvider {
	pub fn key(self) -> &'static str {
		match self {
			Self::Whisper => "whisper",
			Self::Ollama => "ollama",
			Self::OpenRouter => "openrouter",
		}
	}

	pub fn label(self) -> &'static str {
		match self {
			Self::Whisper => "whisper.cpp",
			Self::Ollama => "Ollama",
			Self::OpenRouter => "OpenRouter",
		}
	}

	pub fn help(self) -> &'static str {
		match self {
			Self::Whisper => {
				"Whisper transcribes recordings and Ollama extracts task details. Tap the microphone again to finish, or record for up to 2 minutes."
			}
			Self::Ollama => {
				"Use an Ollama chat model that accepts WAV audio and returns structured output. Recordings go to your configured Ollama server."
			}
			Self::OpenRouter => {
				"Use an OpenRouter chat model that accepts WAV audio and returns structured output, or a transcription model such as openai/whisper-large-v3. A transcript is read by the Text extraction model. Recordings and the current task draft go to OpenRouter for processing, or the transcript and draft to Ollama when Text extraction uses it."
			}
		}
	}
}

/// Model IDs use the same settings keys on desktop and mobile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ModelId {
	VoiceOllama,
	VoiceOpenRouter,
	ImageOllama,
	ImageOpenRouter,
	ExtractionOllama,
	ExtractionOpenRouter,
}

impl ModelId {
	pub const ALL: [Self; 6] = [
		Self::VoiceOllama,
		Self::VoiceOpenRouter,
		Self::ImageOllama,
		Self::ImageOpenRouter,
		Self::ExtractionOllama,
		Self::ExtractionOpenRouter,
	];

	pub const SAVE_DELAY: std::time::Duration = std::time::Duration::from_millis(500);

	pub fn key(self) -> &'static str {
		match self {
			Self::VoiceOllama => "model",
			Self::VoiceOpenRouter => "voice_openrouter_model",
			Self::ImageOllama => "image_ollama_model",
			Self::ImageOpenRouter => "image_openrouter_model",
			Self::ExtractionOllama => "extraction_ollama_model",
			Self::ExtractionOpenRouter => "extraction_openrouter_model",
		}
	}

	pub fn value(self, settings: &Settings) -> &str {
		match self {
			Self::VoiceOllama => &settings.model,
			Self::VoiceOpenRouter => &settings.voice_openrouter_model,
			Self::ImageOllama => &settings.image_ollama_model,
			Self::ImageOpenRouter => &settings.image_openrouter_model,
			Self::ExtractionOllama => &settings.extraction_ollama_model,
			Self::ExtractionOpenRouter => &settings.extraction_openrouter_model,
		}
	}

	pub fn set(self, settings: &mut Settings, value: String) {
		match self {
			Self::VoiceOllama => settings.model = value,
			Self::VoiceOpenRouter => settings.voice_openrouter_model = value,
			Self::ImageOllama => settings.image_ollama_model = value,
			Self::ImageOpenRouter => settings.image_openrouter_model = value,
			Self::ExtractionOllama => settings.extraction_ollama_model = value,
			Self::ExtractionOpenRouter => settings.extraction_openrouter_model = value,
		}
	}
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
	pub voice_provider: VoiceProvider,
	pub binary: String,
	pub whisper_url: String,
	pub whisper_model: String,
	pub ollama_url: String,
	pub model: String,
	pub voice_openrouter_model: String,
	pub image_ollama_url: String,
	pub image_provider: String,
	pub image_ollama_model: String,
	pub image_openrouter_model: String,
	pub extraction_ollama_url: String,
	pub extraction_ollama_model: String,
	pub extraction_openrouter_model: String,
	/// "ollama" or "openrouter": which reads events out of typed or pasted text.
	pub extraction_provider: String,
}
impl Default for Settings {
	fn default() -> Self {
		Self {
			voice_provider: VoiceProvider::Whisper,
			binary: "whisper-cli".into(),
			whisper_url: String::new(),
			whisper_model: String::new(),
			ollama_url: "http://localhost:11434".into(),
			model: String::new(),
			voice_openrouter_model: String::new(),
			image_ollama_url: "http://localhost:11434".into(),
			image_provider: "ollama".into(),
			image_ollama_model: String::new(),
			image_openrouter_model: String::new(),
			extraction_ollama_url: "http://localhost:11434".into(),
			extraction_ollama_model: String::new(),
			extraction_openrouter_model: String::new(),
			extraction_provider: "ollama".into(),
		}
	}
}

/// The OpenRouter API key, sealed (see [`crate::sealed`]). It is a shared
/// setting, so database sync brings it to every device.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OpenRouterSettings {
	pub api_key: String,
}

impl OpenRouterSettings {
	pub fn is_empty(&self) -> bool {
		self.api_key.is_empty()
	}
}

/// The saved OpenRouter API key, decrypted, or empty when there is none or
/// this device cannot open it. See [`crate::sealed`].
pub fn openrouter_token() -> String {
	crate::sealed::read(crate::sealed::Token::OpenRouter)
		.token()
		.unwrap_or_default()
}

/// What a model server said went wrong, as a sentence, from an error body:
/// OpenRouter's `{"error":{"message":…}}`, with the upstream provider's own
/// error when it passed one on, or Ollama's `{"error":"…"}`.
pub(crate) fn error_detail(body: &str) -> Option<String> {
	let value: serde_json::Value = serde_json::from_str(body).ok()?;
	let error = &value["error"];
	let message = error["message"].as_str().or(error.as_str())?.trim();
	if message.is_empty() {
		return None;
	}
	let mut detail = message.to_owned();
	// "Provider returned error" alone says nothing; the provider's raw answer,
	// often JSON of its own, usually says what was wrong with the request.
	if let Some(raw) = error["metadata"]["raw"].as_str().map(str::trim)
		&& !raw.is_empty()
	{
		let upstream = error_detail(raw).unwrap_or_else(|| raw.to_owned());
		detail = format!("{}: {upstream}", detail.trim_end_matches('.'));
	}
	if detail.chars().count() > 300 {
		detail = detail.chars().take(299).collect::<String>() + "…";
	} else if !detail.ends_with(['.', '!', '?']) {
		detail.push('.');
	}
	Some(detail)
}

fn require_openrouter_token() -> anyhow::Result<String> {
	let token = openrouter_token();
	anyhow::ensure!(
		!token.is_empty(),
		"Save an OpenRouter token in Settings → AI, or enter its encryption password in Settings → Application to unlock it."
	);
	Ok(token)
}
