//! Just enough of the ZIP format to pack files and to read ordinary archives.

use std::io::{Read, Write};

use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::{Compression, Crc};

const LOCAL: u32 = 0x0403_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const END: u32 = 0x0605_4b50;
const STORED: u16 = 0;
const DEFLATED: u16 = 8;
/// Names are UTF-8.
const UTF8: u16 = 1 << 11;
/// 1980-01-01, the earliest date there is. When a file was packed is no
/// one's business, and the same files give the same archive.
const DATE: u16 = 0x21;

/// An archive being written.
#[derive(Default)]
pub struct Writer {
	bytes: Vec<u8>,
	central: Vec<u8>,
	count: u16,
}

fn crc(data: &[u8]) -> u32 {
	let mut crc = Crc::new();
	crc.update(data);
	crc.sum()
}

fn small(value: usize) -> Result<u32, String> {
	u32::try_from(value).map_err(|_| "The archive would be too large.".into())
}

impl Writer {
	pub fn add(&mut self, name: &str, data: &[u8]) -> Result<(), String> {
		let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
		let packed = encoder
			.write_all(data)
			.and_then(|()| encoder.finish())
			.map_err(|error| error.to_string())?;
		let offset = small(self.bytes.len())?;
		let length = u16::try_from(name.len()).map_err(|_| "A file's name is too long.")?;
		let mut head = Vec::with_capacity(26);
		for part in [20, UTF8, DEFLATED, 0, DATE] {
			head.extend_from_slice(&u16::to_le_bytes(part));
		}
		for part in [crc(data), small(packed.len())?, small(data.len())?] {
			head.extend_from_slice(&part.to_le_bytes());
		}
		head.extend_from_slice(&length.to_le_bytes());
		head.extend_from_slice(&[0, 0]);

		self.bytes.extend_from_slice(&LOCAL.to_le_bytes());
		self.bytes.extend_from_slice(&head);
		self.bytes.extend_from_slice(name.as_bytes());
		self.bytes.extend_from_slice(&packed);

		self.central.extend_from_slice(&CENTRAL.to_le_bytes());
		self.central.extend_from_slice(&20_u16.to_le_bytes());
		self.central.extend_from_slice(&head);
		// No comment, first disk, and no attributes.
		self.central.extend_from_slice(&[0; 10]);
		self.central.extend_from_slice(&offset.to_le_bytes());
		self.central.extend_from_slice(name.as_bytes());
		self.count = self
			.count
			.checked_add(1)
			.ok_or("There are too many files.")?;
		Ok(())
	}

	pub fn finish(mut self) -> Result<Vec<u8>, String> {
		let offset = small(self.bytes.len())?;
		let length = small(self.central.len())?;
		self.bytes.extend_from_slice(&self.central);
		self.bytes.extend_from_slice(&END.to_le_bytes());
		self.bytes.extend_from_slice(&[0; 4]);
		for _ in 0..2 {
			self.bytes.extend_from_slice(&self.count.to_le_bytes());
		}
		self.bytes.extend_from_slice(&length.to_le_bytes());
		self.bytes.extend_from_slice(&offset.to_le_bytes());
		self.bytes.extend_from_slice(&[0, 0]);
		Ok(self.bytes)
	}
}

struct Entry {
	name: String,
	method: u16,
	crc: u32,
	packed: usize,
	size: usize,
	offset: usize,
}

/// An archive being read.
pub struct Archive<'a> {
	bytes: &'a [u8],
	entries: Vec<Entry>,
}

/// More than any file in an archive meant for this app has.
const MAX_FILE: usize = 512 * 1024 * 1024;

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
	Some(u16::from_le_bytes(
		bytes.get(at..at.checked_add(2)?)?.try_into().ok()?,
	))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
	Some(u32::from_le_bytes(
		bytes.get(at..at.checked_add(4)?)?.try_into().ok()?,
	))
}

/// Whether these bytes begin like an archive.
pub fn is_archive(bytes: &[u8]) -> bool {
	bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06")
}

impl<'a> Archive<'a> {
	pub fn open(bytes: &'a [u8]) -> Result<Self, String> {
		Self::entries(bytes)
			.map(|entries| Self { bytes, entries })
			.ok_or_else(|| "The archive is damaged.".into())
	}

	fn entries(bytes: &[u8]) -> Option<Vec<Entry>> {
		// The end has a comment of up to 64 KB behind it.
		let last = bytes.len().checked_sub(22)?;
		let end = (last.saturating_sub(65_535)..=last)
			.rev()
			.find(|at| u32_at(bytes, *at) == Some(END))?;
		let count = u16_at(bytes, end + 10)?;
		let mut at = u32_at(bytes, end + 16)? as usize;
		let mut entries = Vec::new();
		for _ in 0..count {
			if u32_at(bytes, at)? != CENTRAL {
				return None;
			}
			let name = u16_at(bytes, at + 28)? as usize;
			let extra = u16_at(bytes, at + 30)? as usize;
			let comment = u16_at(bytes, at + 32)? as usize;
			entries.push(Entry {
				name: String::from_utf8_lossy(bytes.get(at + 46..at + 46 + name)?).into_owned(),
				method: u16_at(bytes, at + 10)?,
				crc: u32_at(bytes, at + 16)?,
				packed: u32_at(bytes, at + 20)? as usize,
				size: u32_at(bytes, at + 24)? as usize,
				offset: u32_at(bytes, at + 42)? as usize,
			});
			at += 46 + name + extra + comment;
		}
		Some(entries)
	}

	pub fn names(&self) -> impl Iterator<Item = &str> {
		self.entries.iter().map(|entry| entry.name.as_str())
	}

	pub fn has(&self, name: &str) -> bool {
		self.names().any(|known| known == name)
	}

	pub fn read(&self, name: &str) -> Result<Vec<u8>, String> {
		let entry = self
			.entries
			.iter()
			.find(|entry| entry.name == name)
			.ok_or_else(|| format!("{name} is missing from the archive."))?;
		let damaged = || format!("{name} is damaged.");
		if entry.size > MAX_FILE {
			return Err(format!("{name} is too large."));
		}
		// The local header has a length of its own for what is before the data.
		let names = u16_at(self.bytes, entry.offset + 26).ok_or_else(damaged)? as usize;
		let extra = u16_at(self.bytes, entry.offset + 28).ok_or_else(damaged)? as usize;
		let from = entry.offset + 30 + names + extra;
		let packed = self
			.bytes
			.get(from..from + entry.packed)
			.ok_or_else(damaged)?;
		let data = match entry.method {
			STORED => packed.to_vec(),
			DEFLATED => {
				let mut data = Vec::new();
				DeflateDecoder::new(packed)
					.take(entry.size as u64 + 1)
					.read_to_end(&mut data)
					.map_err(|_| damaged())?;
				data
			}
			_ => return Err(format!("{name} is packed in a way this app cannot read.")),
		};
		if data.len() != entry.size || crc(&data) != entry.crc {
			return Err(damaged());
		}
		Ok(data)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn packed() -> Vec<u8> {
		let mut writer = Writer::default();
		writer.add("a.txt", &b"hello ".repeat(500)).unwrap();
		writer.add("ordner/ü.json", b"").unwrap();
		writer.finish().unwrap()
	}

	#[test]
	fn what_is_packed_comes_out_again() {
		let bytes = packed();
		assert!(is_archive(&bytes) && bytes.len() < 500);
		let archive = Archive::open(&bytes).unwrap();
		assert_eq!(
			archive.names().collect::<Vec<_>>(),
			["a.txt", "ordner/ü.json"]
		);
		assert_eq!(archive.read("a.txt").unwrap(), b"hello ".repeat(500));
		assert_eq!(archive.read("ordner/ü.json").unwrap(), b"");
		assert!(archive.read("b.txt").is_err());
	}

	#[test]
	fn other_programs_can_read_it() {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("a.zip");
		std::fs::write(&path, packed()).unwrap();
		// Not every machine has it.
		if let Ok(output) = std::process::Command::new("unzip")
			.arg("-t")
			.arg(&path)
			.output()
		{
			assert!(
				output.status.success(),
				"{}",
				String::from_utf8_lossy(&output.stdout)
			);
		}
	}

	#[test]
	fn damage_is_noticed_wherever_it_is() {
		let whole = packed();
		assert!(Archive::open(b"").is_err());
		assert!(Archive::open(b"PK\x03\x04 and nothing else of it").is_err());
		for at in 0..whole.len() {
			let mut bytes = whole.clone();
			bytes[at] ^= 0x5a;
			// Whatever it finds, it must not panic or read anything wrong.
			if let Ok(archive) = Archive::open(&bytes)
				&& let Ok(data) = archive.read("a.txt")
			{
				assert_eq!(data, b"hello ".repeat(500));
			}
			let _ = Archive::open(&whole[..at]).map(|archive| archive.read("a.txt"));
		}
	}
}
