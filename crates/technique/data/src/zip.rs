//! The entries of a zip archive, read from its central directory: each one's name and bytes, stored or deflated
//! (`flate2`), as PKWARE's APPNOTE describes them (4.3.7, 4.3.12, 4.3.16); zip64 is not read. What a zipped Shapefile
//! and a SOG file are read from.

use crate::bounds;
use std::borrow::Cow;

/// The signature of a zip's local file header
const LOCAL: u32 = 0x0403_4b50;
/// The signature of an entry of a zip's central directory
const CENTRAL: u32 = 0x0201_4b50;
/// The signature of the end of the central directory
const END: u32 = 0x0605_4b50;
/// Stored without compression
const STORED: u16 = 0;
/// Deflated
const DEFLATED: u16 = 8;

/// An entry of a zip archive
#[derive(Debug)]
pub struct Entry<'a> {
    /// Its name, with its folders
    pub name: String,
    /// Its compression method: 0 stored, 8 deflated
    pub method: u16,
    /// Its bytes as the archive holds them
    pub data: &'a [u8],
}

impl Entry<'_> {
    /// Its bytes, inflated when deflated
    ///
    /// # Errors
    /// A compression other than deflate, or deflated bytes that do not inflate, or do out of proportion (`bounds`)
    pub fn bytes(&self) -> Result<Cow<'_, [u8]>, String> {
        match self.method {
            STORED => Ok(Cow::Borrowed(self.data)),
            DEFLATED => {
                let inflated = bounds::read_to_end(flate2::read::DeflateDecoder::new(self.data), self.data.len())
                    .map_err(|e| format!("{}: {e}", self.name))?;

                Ok(Cow::Owned(inflated))
            }
            other => Err(format!("{}: a zip compression other than deflate ({other})", self.name)),
        }
    }
}

/// The little-endian u16 at `at`, an error past the end
fn u16_at(bytes: &[u8], at: usize) -> Result<u16, String> {
    bytes
        .get(at..at + 2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .ok_or_else(|| "a zip archive cut short".to_owned())
}

/// The little-endian u32 at `at`, an error past the end
fn u32_at(bytes: &[u8], at: usize) -> Result<u32, String> {
    bytes
        .get(at..at + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| "a zip archive cut short".to_owned())
}

/// The entries of a zip archive, from its central directory
///
/// # Errors
/// What is not a zip archive, or one cut short
pub fn entries(bytes: &[u8]) -> Result<Vec<Entry<'_>>, String> {
    // The end of the central directory: within the last 64 KB (its comment), searched backwards
    let from = bytes.len().saturating_sub(22 + 0xffff);
    let end = (from..bytes.len().saturating_sub(21))
        .rev()
        .find(|&at| u32_at(bytes, at).is_ok_and(|s| s == END))
        .ok_or("not a zip archive")?;
    let count = usize::from(u16_at(bytes, end + 10)?);
    let mut at = u32_at(bytes, end + 16)? as usize;
    let mut out = Vec::with_capacity(count);

    for _ in 0..count {
        if u32_at(bytes, at)? != CENTRAL {
            return Err("a malformed zip directory".to_owned());
        }

        let method = u16_at(bytes, at + 10)?;
        let size = u32_at(bytes, at + 20)? as usize;
        let name_len = usize::from(u16_at(bytes, at + 28)?);
        let extra_len = usize::from(u16_at(bytes, at + 30)?);
        let comment_len = usize::from(u16_at(bytes, at + 32)?);
        let local = u32_at(bytes, at + 42)? as usize;
        let name = bytes
            .get(at + 46..at + 46 + name_len)
            .ok_or("a zip archive cut short")?;

        if u32_at(bytes, local)? != LOCAL {
            return Err("a malformed zip entry".to_owned());
        }

        // The data after the local header, its own name and extra field
        let start = local + 30 + usize::from(u16_at(bytes, local + 26)?) + usize::from(u16_at(bytes, local + 28)?);
        // A size read from the file: its end checked (on wasm32, a sum past 4 GB wraps)
        let data = start
            .checked_add(size)
            .and_then(|end| bytes.get(start..end))
            .ok_or("a zip entry cut short")?;

        out.push(Entry {
            name: String::from_utf8_lossy(name).into_owned(),
            method,
            data,
        });
        at += 46 + name_len + extra_len + comment_len;
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_not_a_zip_is_refused() {
        assert!(entries(b"PK\x03\x04 nothing else").is_err());
    }

    #[test]
    fn entries_deflated_and_stored_are_read_back() {
        // Written by Python's zipfile: forty `a` deflated, then `WGS 84` stored
        let archive =
            b"PK\x03\x04\x14\x00\x00\x00\x08\x00\x00\x00!\x00%\x8a[\xc9\x06\x00\x00\x00(\x00\x00\x00\x0a\x00\x00\
            \x00data/a.shpKL$\x0e\x00\x00PK\x03\x04\x14\x00\x00\x00\x00\x00\x00\x00!\x00W\xb3D\x9d\x06\x00\x00\
            \x00\x06\x00\x00\x00\x0a\x00\x00\x00data/a.prjWGS 84PK\x01\x02\x14\x03\x14\x00\x00\x00\x08\x00\x00\
            \x00!\x00%\x8a[\xc9\x06\x00\x00\x00(\x00\x00\x00\x0a\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x80\
            \x01\x00\x00\x00\x00data/a.shpPK\x01\x02\x14\x03\x14\x00\x00\x00\x00\x00\x00\x00!\x00W\xb3D\x9d\x06\
            \x00\x00\x00\x06\x00\x00\x00\x0a\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x80\x01.\x00\x00\x00dat\
            a/a.prjPK\x05\x06\x00\x00\x00\x00\x02\x00\x02\x00p\x00\x00\x00\x5c\x00\x00\x00\x00\x00";
        let entries = entries(archive).unwrap();
        let read: Vec<_> = entries
            .iter()
            .map(|e| (&*e.name, e.bytes().unwrap().into_owned()))
            .collect();

        assert_eq!(
            read,
            [("data/a.shp", vec![b'a'; 40]), ("data/a.prj", b"WGS 84".to_vec())]
        );
    }
}
