//! The bytes of a task's input and output (`task`, `street_wind`): numbers, counts and texts written one after the
//! other, read back in the same order.

/// The error of bytes cut short
pub(super) fn cut() -> String {
    "a task's bytes: cut short".to_owned()
}

/// Fields written one after the other, little-endian: a count as u32, a number as f64, a text as its bytes after their
/// count
#[derive(Default)]
pub(super) struct Writer(pub Vec<u8>);

impl Writer {
    pub fn count(&mut self, count: usize) {
        self.0.extend_from_slice(&(count as u32).to_le_bytes());
    }

    pub fn number(&mut self, number: f64) {
        self.0.extend_from_slice(&number.to_le_bytes());
    }

    pub fn text(&mut self, text: &str) {
        self.count(text.len());
        self.0.extend_from_slice(text.as_bytes());
    }

    /// A text or none: a flag, then the text
    pub fn maybe(&mut self, text: Option<&str>) {
        self.0.push(u8::from(text.is_some()));
        if let Some(text) = text {
            self.text(text);
        }
    }
}

/// The fields `Writer` wrote, read in the same order
pub(super) struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    pub fn take(&mut self, length: usize) -> Result<&'a [u8], String> {
        let (taken, rest) = self.0.split_at_checked(length).ok_or_else(cut)?;

        self.0 = rest;

        Ok(taken)
    }

    pub fn count(&mut self) -> Result<usize, String> {
        let bytes = self.take(4)?.try_into().map_err(|_| cut())?;

        Ok(u32::from_le_bytes(bytes) as usize)
    }

    pub fn number(&mut self) -> Result<f64, String> {
        Ok(f64::from_le_bytes(self.take(8)?.try_into().map_err(|_| cut())?))
    }

    pub fn text(&mut self) -> Result<String, String> {
        let length = self.count()?;

        String::from_utf8(self.take(length)?.to_vec()).map_err(|e| format!("a task's bytes: {e}"))
    }

    pub fn maybe(&mut self) -> Result<Option<String>, String> {
        if self.take(1)?[0] == 0 {
            return Ok(None);
        }

        self.text().map(Some)
    }
}
