//! The encodings of the texts of files that are not always UTF-8: a Shapefile's attributes (`shapefile`), a CSV
//! (`csv`). UTF-8, Windows-1252, Latin-1 and the DOS code pages 437 and 850: isard has no table of the others.

/// Windows-1252's characters for the bytes 0x80 to 0x9F (the rest are Latin-1's)
const WINDOWS_1252: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’',
    '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

/// DOS code page 437's characters for the bytes 0x80 to 0xFF
const CP437: [char; 128] = [
    'Ç', 'ü', 'é', 'â', 'ä', 'à', 'å', 'ç', 'ê', 'ë', 'è', 'ï', 'î', 'ì', 'Ä', 'Å', 'É', 'æ', 'Æ', 'ô', 'ö', 'ò', 'û',
    'ù', 'ÿ', 'Ö', 'Ü', '¢', '£', '¥', '₧', 'ƒ', 'á', 'í', 'ó', 'ú', 'ñ', 'Ñ', 'ª', 'º', '¿', '⌐', '¬', '½', '¼', '¡',
    '«', '»', '░', '▒', '▓', '│', '┤', '╡', '╢', '╖', '╕', '╣', '║', '╗', '╝', '╜', '╛', '┐', '└', '┴', '┬', '├', '─',
    '┼', '╞', '╟', '╚', '╔', '╩', '╦', '╠', '═', '╬', '╧', '╨', '╤', '╥', '╙', '╘', '╒', '╓', '╫', '╪', '┘', '┌', '█',
    '▄', '▌', '▐', '▀', 'α', 'ß', 'Γ', 'π', 'Σ', 'σ', 'µ', 'τ', 'Φ', 'Θ', 'Ω', 'δ', '∞', 'φ', 'ε', '∩', '≡', '±', '≥',
    '≤', '⌠', '⌡', '÷', '≈', '°', '∙', '·', '√', 'ⁿ', '²', '■', '\u{a0}',
];

/// DOS code page 850's characters for the bytes 0x80 to 0xFF
const CP850: [char; 128] = [
    'Ç', 'ü', 'é', 'â', 'ä', 'à', 'å', 'ç', 'ê', 'ë', 'è', 'ï', 'î', 'ì', 'Ä', 'Å', 'É', 'æ', 'Æ', 'ô', 'ö', 'ò', 'û',
    'ù', 'ÿ', 'Ö', 'Ü', 'ø', '£', 'Ø', '×', 'ƒ', 'á', 'í', 'ó', 'ú', 'ñ', 'Ñ', 'ª', 'º', '¿', '®', '¬', '½', '¼', '¡',
    '«', '»', '░', '▒', '▓', '│', '┤', 'Á', 'Â', 'À', '©', '╣', '║', '╗', '╝', '¢', '¥', '┐', '└', '┴', '┬', '├', '─',
    '┼', 'ã', 'Ã', '╚', '╔', '╩', '╦', '╠', '═', '╬', '¤', 'ð', 'Ð', 'Ê', 'Ë', 'È', 'ı', 'Í', 'Î', 'Ï', '┘', '┌', '█',
    '▄', '¦', 'Ì', '▀', 'Ó', 'ß', 'Ô', 'Ò', 'õ', 'Õ', 'µ', 'þ', 'Þ', 'Ú', 'Û', 'Ù', 'ý', 'Ý', '¯', '´', '\u{ad}', '±',
    '‗', '¾', '¶', '§', '÷', '¸', '°', '¨', '·', '¹', '³', '²', '■', '\u{a0}',
];

/// How a file's texts are encoded
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Encoding {
    Utf8,
    Windows1252,
    Latin1,
    Dos437,
    Dos850,
}

impl Encoding {
    /// The encoding a `.cpg` names; None for one not read here
    pub(super) fn named(label: &str) -> Option<Self> {
        let label = label.trim().to_lowercase();
        let label = label.strip_prefix("ansi_").unwrap_or(&label);

        match label {
            "utf-8" | "utf8" | "65001" => Some(Self::Utf8),
            "1252" | "windows-1252" | "cp1252" => Some(Self::Windows1252),
            "iso-8859-1" | "iso8859-1" | "88591" | "8859_1" | "latin1" => Some(Self::Latin1),
            _ => None,
        }
    }

    /// The encoding of a `.dbf` without a `.cpg`: by the code page its header names (byte 29), DOS 437 or
    /// DOS 850 for the codes GDAL reads so (`GetEncodingFromLDIDNumber`), else Windows-1252: isard has no
    /// table of the other code pages GDAL knows
    pub(super) fn of_code_page(byte: u8) -> Self {
        match byte {
            1 | 11 | 13 | 15 | 17 | 21 | 24 | 25 | 27 => Self::Dos437,
            2 | 10 | 14 | 16 | 18 | 20 | 22 | 26 | 29 | 37 | 55 => Self::Dos850,
            _ => Self::Windows1252,
        }
    }

    pub(super) fn decode(self, bytes: &[u8]) -> String {
        let dos = |page: &[char; 128]| {
            bytes
                .iter()
                .map(|&b| match b {
                    0x80.. => page[usize::from(b - 0x80)],
                    _ => char::from(b),
                })
                .collect()
        };

        match self {
            Self::Dos437 => dos(&CP437),
            Self::Dos850 => dos(&CP850),
            Self::Utf8 => String::from_utf8_lossy(bytes).into_owned(),
            Self::Latin1 => bytes.iter().map(|&b| char::from(b)).collect(),
            Self::Windows1252 => bytes
                .iter()
                .map(|&b| match b {
                    0x80..=0x9f => WINDOWS_1252[usize::from(b - 0x80)],
                    _ => char::from(b),
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dbf_of_a_dos_code_page_is_read_in_it() {
        // GDAL's table (`GetEncodingFromLDIDNumber`, `ogrshapelayer.cpp`): the codes of 437, then of 850
        for byte in [1, 11, 13, 15, 17, 21, 24, 25, 27] {
            assert_eq!(Encoding::of_code_page(byte), Encoding::Dos437, "{byte}");
        }
        for byte in [2, 10, 14, 16, 18, 20, 22, 26, 29, 37, 55] {
            assert_eq!(Encoding::of_code_page(byte), Encoding::Dos850, "{byte}");
        }
        for byte in [0, 3, 88, 89] {
            assert_eq!(Encoding::of_code_page(byte), Encoding::Windows1252, "{byte}");
        }
    }

    #[test]
    fn texts_in_windows_1252_when_they_are_not_utf8() {
        assert_eq!(
            Encoding::Windows1252.decode(b"Saint-\xc9tienne \x80"),
            "Saint-Étienne €"
        );
        assert_eq!(Encoding::named("ANSI_1252"), Some(Encoding::Windows1252));
    }
}
