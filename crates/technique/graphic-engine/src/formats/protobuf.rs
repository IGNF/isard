//! The protobuf wire format read field by field, bounds-checked: a truncated or malformed message ends the reading
//! with an error, never a panic or an allocation past its bytes. What the fields mean is the caller's: the vector
//! tiles (`isard-layers::vector_tiles::mvt`) and the glyph ranges read their own messages with it.

use std::fmt;

/// Why a message cannot be read
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// A field, a length or a varint runs past the end of the message
    CutShort,
    /// A varint takes more than ten bytes
    VarintTooLong,
    /// A field's number does not fit in 32 bits
    FieldNumberTooLarge,
    /// A field's wire type is not one protobuf has (the deprecated groups, 3 and 4, among them)
    WireType(u8),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::CutShort => write!(f, "protobuf: a field cut short"),
            Error::VarintTooLong => write!(f, "protobuf: a varint past ten bytes"),
            Error::FieldNumberTooLarge => write!(f, "protobuf: a field number past 32 bits"),
            Error::WireType(wire) => write!(f, "protobuf: wire type {wire}"),
        }
    }
}

impl std::error::Error for Error {}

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

    /// Whether every byte was read
    #[must_use]
    pub fn is_at_end(&self) -> bool {
        self.at >= self.bytes.len()
    }

    /// The next field, its number and value; None at the end of the message
    ///
    /// # Errors
    ///
    /// The message is cut short, or has a wire type protobuf does not have
    pub fn field(&mut self) -> Result<Option<(u32, Wire<'a>)>, Error> {
        if self.is_at_end() {
            return Ok(None);
        }

        let key = self.varint()?;
        let number = u32::try_from(key >> 3).map_err(|_| Error::FieldNumberTooLarge)?;
        let value = match key & 7 {
            0 => Wire::Varint(self.varint()?),
            1 => Wire::Fixed64(self.array()?),
            2 => {
                let length = usize::try_from(self.varint()?).map_err(|_| Error::CutShort)?;

                Wire::Bytes(self.take(length)?)
            }
            5 => Wire::Fixed32(self.array()?),
            wire => return Err(Error::WireType(wire as u8)),
        };

        Ok(Some((number, value)))
    }

    /// A varint
    ///
    /// # Errors
    ///
    /// Cut short, or longer than ten bytes
    pub fn varint(&mut self) -> Result<u64, Error> {
        let mut value = 0u64;

        for shift in (0..70).step_by(7) {
            let byte = *self.bytes.get(self.at).ok_or(Error::CutShort)?;

            self.at += 1;
            value |= u64::from(byte & 0x7f).checked_shl(shift).unwrap_or(0);
            if byte < 0x80 {
                return Ok(value);
            }
        }

        Err(Error::VarintTooLong)
    }

    /// The next `length` bytes
    fn take(&mut self, length: usize) -> Result<&'a [u8], Error> {
        let end = self
            .at
            .checked_add(length)
            .filter(|&end| end <= self.bytes.len())
            .ok_or(Error::CutShort)?;
        let bytes = &self.bytes[self.at..end];

        self.at = end;

        Ok(bytes)
    }

    /// The next `N` bytes
    fn array<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        let mut out = [0; N];

        out.copy_from_slice(self.take(N)?);

        Ok(out)
    }
}

/// A zigzag-encoded varint decoded (`sint32`, `sint64`)
#[must_use]
pub fn zigzag(value: u64) -> i64 {
    (value >> 1) as i64 ^ -((value & 1) as i64)
}

/// The varints of a packed field, read one at a time (no list made of them)
#[derive(Clone, Debug)]
pub struct Varints<'a> {
    reader: Reader<'a>,
}

impl<'a> Varints<'a> {
    /// The varints of `bytes`, a packed field's
    #[must_use]
    pub fn new(bytes: &'a [u8]) -> Self {
        Self {
            reader: Reader::new(bytes),
        }
    }
}

impl Iterator for Varints<'_> {
    type Item = Result<u64, Error>;

    fn next(&mut self) -> Option<Self::Item> {
        (!self.reader.is_at_end()).then(|| self.reader.varint())
    }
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
        assert_eq!(Reader::new(&[0x1a, 5, 1, 2]).field(), Err(Error::CutShort));
        assert_eq!(Reader::new(&[0x08, 0x80]).field(), Err(Error::CutShort));
        assert_eq!(Reader::new(&[0x0b]).field(), Err(Error::WireType(3)));
        assert_eq!(Reader::new(&[0xff; 11]).varint(), Err(Error::VarintTooLong));
    }

    #[test]
    fn a_ten_byte_varint_is_read_whole() {
        // -1 as an int64: ten bytes, then the next field
        let mut bytes = vec![0x08];

        bytes.extend([0xff; 9]);
        bytes.extend([0x01, 0x10, 0x05]);

        let mut reader = Reader::new(&bytes);

        assert_eq!(reader.field(), Ok(Some((1, Wire::Varint(u64::MAX)))));
        assert_eq!(reader.field(), Ok(Some((2, Wire::Varint(5)))));
    }

    #[test]
    fn zigzag_and_packed() {
        assert_eq!([0, 1, 2, 3, 4].map(zigzag), [0, -1, 1, -2, 2]);
        assert_eq!(
            Varints::new(&[1, 0xac, 0x02, 0]).collect::<Result<Vec<_>, _>>(),
            Ok(vec![1, 300, 0])
        );
        assert_eq!(
            Varints::new(&[0x80]).collect::<Result<Vec<_>, _>>(),
            Err(Error::CutShort)
        );
    }
}
