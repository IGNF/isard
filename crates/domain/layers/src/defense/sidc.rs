//! A symbol identification code (SIDC) read in either form, for the tactical graphics and the symbols alike:
//! MIL-STD-2525C's letters (up to 15, `SFGPUCI----D---`) or the 20 digits of MIL-STD-2525D and APP-6D
//! (`10031000151211000000`), which 10 more may follow (`130310001412110000000000000000`).

/// A symbol code, upper case and of its full length
pub(crate) enum Sidc {
    /// 15 letters: scheme, affiliation, dimension, status, function (6), modifiers (2), country (2), order of
    /// battle. The characters a code leaves out or writes `*` are `-`
    Letters(String),
    /// 20 digits: version (2), context, standard identity, symbol set (2), status, headquarters and task force,
    /// amplifier (2), entity (6), sector 1 and sector 2 modifiers (2 each)
    Digits(String),
}

impl Sidc {
    /// A code read; none when it is neither form
    pub(crate) fn read(sidc: &str) -> Option<Self> {
        let code = sidc.trim().to_ascii_uppercase();

        // The 10 digits that may follow (their country, their originator's use) change nothing drawn here
        if matches!(code.len(), 20 | 30) && code.bytes().all(|byte| byte.is_ascii_digit()) {
            return Some(Self::Digits(code[..20].to_owned()));
        }

        let letters = code.len() <= 15
            && !code.is_empty()
            && code
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'*');

        letters.then(|| Self::Letters(format!("{:-<15}", code.replace('*', "-"))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_letter_code_is_filled_with_dashes() {
        let Some(Sidc::Letters(code)) = Sidc::read(" sfgpuci***d ") else {
            panic!("a letter code");
        };

        assert_eq!(code, "SFGPUCI---D----");
    }

    #[test]
    fn twenty_digits_are_a_numeric_code() {
        assert!(matches!(Sidc::read("10031000151211000000"), Some(Sidc::Digits(_))));
        assert!(Sidc::read("1003100015121100000000").is_none());

        let Some(Sidc::Digits(code)) = Sidc::read("100310001512110000000000000000") else {
            panic!("a code of 30 digits");
        };

        assert_eq!(code, "10031000151211000000");
        assert!(Sidc::read("").is_none());
    }
}
