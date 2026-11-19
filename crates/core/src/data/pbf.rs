//! The protobuf wire format read field by field, bounds-checked: a truncated or malformed message ends the reading
//! with an error, never a panic or an allocation past its bytes.

/// A field's value as the wire carries it
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wire<'a> {
    /// A varint (wire type 0)
    Varint(u64),
    /// Eight bytes (wire type 1)
    Fixed64([u8; 8]),
    /// Bytes of a given length (wire type 2): a string, a message, a packed array
    Bytes(&'a [u8]),
    /// Four bytes (wire type 5)
    Fixed32([u8; 4]),
}

/// A reader over a message's bytes
#[derive(Clone, Debug)]
pub struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    /// A reader at the start of `bytes`
    #[must_use]
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    /// The next field, its number and value; None at the end of the message
    ///
    /// # Errors
    ///
    /// The message is cut short, or has a wire type protobuf does not have (groups among them)
    pub fn field(&mut self) -> Result<Option<(u32, Wire<'a>)>, String> {
        if self.at >= self.bytes.len() {
            return Ok(None);
        }

        let key = self.varint()?;
        let number = u32::try_from(key >> 3).map_err(|_| "pbf: a field number past 32 bits")?;
        let value = match key & 7 {
            0 => Wire::Varint(self.varint()?),
            1 => Wire::Fixed64(self.take(8)?.try_into().map_err(|_| "pbf: 8 bytes")?),
            2 => {
                let length = usize::try_from(self.varint()?).map_err(|_| "pbf: a length past the address space")?;

                Wire::Bytes(self.take(length)?)
            }
            5 => Wire::Fixed32(self.take(4)?.try_into().map_err(|_| "pbf: 4 bytes")?),
            wire => return Err(format!("pbf: wire type {wire}")),
        };

        Ok(Some((number, value)))
    }

    /// A varint
    ///
    /// # Errors
    ///
    /// Cut short, or longer than ten bytes
    pub fn varint(&mut self) -> Result<u64, String> {
        let mut value = 0u64;

        for shift in (0..70).step_by(7) {
            let byte = *self.bytes.get(self.at).ok_or("pbf: a varint cut short")?;

            self.at += 1;
            value |= u64::from(byte & 0x7f).checked_shl(shift).unwrap_or(0);
            if byte < 0x80 {
                return Ok(value);
            }
        }

        Err("pbf: a varint past ten bytes".into())
    }

    /// The next `length` bytes
    fn take(&mut self, length: usize) -> Result<&'a [u8], String> {
        let end = self
            .at
            .checked_add(length)
            .filter(|&end| end <= self.bytes.len())
            .ok_or("pbf: a field cut short")?;
        let bytes = &self.bytes[self.at..end];

        self.at = end;

        Ok(bytes)
    }
}

/// A zigzag-encoded varint decoded (`sint32`, `sint64`)
#[must_use]
pub fn zigzag(value: u64) -> i64 {
    (value >> 1) as i64 ^ -((value & 1) as i64)
}

/// The varints of a packed field
///
/// # Errors
///
/// A varint cut short
pub fn packed(bytes: &[u8]) -> Result<Vec<u64>, String> {
    let mut reader = Reader::new(bytes);
    // A varint takes a byte at least: never more values than bytes
    let mut values = Vec::with_capacity(bytes.len() / 2);

    while reader.at < bytes.len() {
        values.push(reader.varint()?);
    }

    Ok(values)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_each_wire_type() {
        // Field 1 varint 300, field 2 fixed64, field 3 bytes "hi", field 4 fixed32
        let mut bytes = vec![0x08, 0xac, 0x02, 0x11];

        bytes.extend(1.5f64.to_le_bytes());
        bytes.extend([0x1a, 2, b'h', b'i', 0x25]);
        bytes.extend(2.5f32.to_le_bytes());

        let mut reader = Reader::new(&bytes);

        assert_eq!(reader.field(), Ok(Some((1, Wire::Varint(300)))));
        assert_eq!(reader.field(), Ok(Some((2, Wire::Fixed64(1.5f64.to_le_bytes())))));
        assert_eq!(reader.field(), Ok(Some((3, Wire::Bytes(b"hi")))));
        assert_eq!(reader.field(), Ok(Some((4, Wire::Fixed32(2.5f32.to_le_bytes())))));
        assert_eq!(reader.field(), Ok(None));
    }

    #[test]
    fn a_message_cut_short_is_an_error() {
        // A length of 5 with 2 bytes left, a varint never ended, a group's wire type
        for bytes in [&[0x1a, 5, 1, 2][..], &[0x08, 0x80], &[0x0b]] {
            assert!(Reader::new(bytes).field().is_err(), "{bytes:?}");
        }
    }

    #[test]
    fn zigzag_and_packed() {
        assert_eq!([0, 1, 2, 3, 4].map(zigzag), [0, -1, 1, -2, 2]);
        assert_eq!(packed(&[1, 0xac, 0x02, 0]), Ok(vec![1, 300, 0]));
        assert!(packed(&[0x80]).is_err());
    }
}
