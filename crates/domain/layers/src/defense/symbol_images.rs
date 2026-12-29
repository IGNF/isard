//! The military symbols' images on the map (#266): points drawn as the standard symbols of their SIDC (NATO APP-6,
//! MIL-STD-2525). A layer asks a provider for the image of a symbol the first time it needs it, as `MapLibre` asks
//! for a style's missing image (`styleimagemissing`), keeps what it needs of it (its name among the map's images,
//! its anchor) and places it as an icon of a symbol layer.
//!
//! The contract is `SymbolImageProvider`: a SIDC, a size and the symbol's fields in, an RGBA image and its anchor out.
//! On the web the application hands milsymbol over as its provider (`isard/military`'s `milsymbolProvider`); natively
//! it gives isard's own symbols (`symbols::DrawnSymbols`, feature `military-symbols`) or a provider of its own. Here
//! is what the layer chooses: the image's name, the size asked, the icon's offset.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

/// CSS pixels across the frame of a symbol, unless the layer says its own
pub const DEFAULT_SIZE: f64 = 30.0;

/// Image pixels per CSS pixel the symbols are asked at: sharp on a dense screen
pub const PIXEL_RATIO: f64 = 2.0;

/// A symbol's image as its provider drew it
#[derive(Clone, Debug, PartialEq)]
pub struct SymbolImage {
    /// Its width, pixels
    pub width: u32,
    /// Its height, pixels
    pub height: u32,
    /// The pixel of the image that stands on the symbol's point, from its top left corner: the frame's center, or
    /// the foot of a headquarters' staff
    pub anchor: [f64; 2],
    /// Its pixels, row by row from the top: red, green, blue, alpha (not premultiplied)
    pub rgba: Vec<u8>,
}

/// The application's symbols: the image of a SIDC. The port a layer of military symbols draws through
pub trait SymbolImageProvider {
    /// The image of the symbol `sidc` (15 letters or 20 digits), `size` pixels across its frame, with its `fields`
    /// (a JSON object: `uniqueDesignation`, `higherFormation`… as the provider names them; `{}` none). None for a
    /// code the provider does not draw: the symbol is then absent from the map
    fn symbol_image(&mut self, sidc: &str, size: f64, fields: &str) -> Option<SymbolImage>;
}

/// A feature's symbol: its code and its fields beside it
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Symbol {
    /// Its code: 15 letters (MIL-STD-2525C) or 20 digits (2525D, APP-6D); empty for a feature without one, which has
    /// no icon
    pub sidc: String,
    /// The provider's fields of the symbol, the text of a JSON object (`{}`: none), passed on as it is
    pub fields: String,
}

/// What a layer asks the provider: a symbol, and the name its image takes among the map's images
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    /// The image's name among the map's images
    pub key: String,
    /// The symbol's code
    pub sidc: String,
    /// Pixels across the frame, in the image
    pub size: f64,
    /// The symbol's fields, the provider's: the text of a JSON object
    pub fields: String,
    /// Image pixels per CSS pixel: how the map's images take it
    pub pixel_ratio: f64,
}

/// A feature's icon in its symbol layer: the image's name (empty: none) and the offset, CSS pixels, that puts the
/// image's anchor on the feature's point
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Icon {
    /// The image's name among the map's images; empty: no icon
    pub image: String,
    /// From the feature's point to the image's center, CSS pixels
    pub offset: [f64; 2],
}

/// The images a layer of military symbols has asked for: each asked once, its offset kept
#[derive(Debug, Default)]
pub struct SymbolImages {
    /// By image name: the icon's offset, or none where the provider drew nothing
    kept: BTreeMap<String, Option<[f64; 2]>>,
}

/// The size asked of the provider for symbols `size` CSS pixels across (the default where none is said)
fn asked_size(size: Option<f64>) -> f64 {
    size.unwrap_or(DEFAULT_SIZE) * PIXEL_RATIO
}

/// The name of a symbol's image among the map's images: its code, its size (in hundredths of a pixel, a whole
/// number) and its fields
#[must_use]
pub fn image_key(symbol: &Symbol, size: f64) -> String {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a size is a few pixels, positive: its hundredths fit"
    )]
    let hundredths = (size * 100.0).round() as u32;

    format!("isard-mil:{}:{hundredths}:{}", symbol.sidc, symbol.fields)
}

impl SymbolImages {
    /// What to ask the provider for `symbols` drawn `size` CSS pixels across: the images not asked yet, each once,
    /// nothing for a symbol without a code
    #[must_use]
    pub fn missing(&self, symbols: &[Symbol], size: Option<f64>) -> Vec<Request> {
        let size = asked_size(size);
        let mut requests: Vec<Request> = Vec::new();
        let mut asked = HashSet::new();

        for symbol in symbols.iter().filter(|symbol| !symbol.sidc.is_empty()) {
            let key = image_key(symbol, size);

            if self.kept.contains_key(&key) || !asked.insert(key.clone()) {
                continue;
            }
            requests.push(Request {
                key,
                sidc: symbol.sidc.clone(),
                size,
                fields: symbol.fields.clone(),
                pixel_ratio: PIXEL_RATIO,
            });
        }

        requests
    }

    /// Keeps the provider's answer to the request `key`: the image's size and anchor (pixels), or none for a symbol
    /// it does not draw, not asked again
    pub fn keep(&mut self, key: &str, image: Option<(u32, u32, f64, f64)>) {
        let offset = image.map(|(width, height, anchor_x, anchor_y)| {
            [
                (f64::from(width) / 2.0 - anchor_x) / PIXEL_RATIO,
                (f64::from(height) / 2.0 - anchor_y) / PIXEL_RATIO,
            ]
        });

        self.kept.insert(key.to_owned(), offset);
    }

    /// Each symbol's icon, in the order of `symbols`: none (an empty name) where its image is not there
    #[must_use]
    pub fn icons(&self, symbols: &[Symbol], size: Option<f64>) -> Vec<Icon> {
        let size = asked_size(size);

        symbols
            .iter()
            .map(|symbol| {
                let key = image_key(symbol, size);

                match self.kept.get(&key) {
                    Some(Some(offset)) => Icon {
                        image: key,
                        offset: *offset,
                    },
                    _ => Icon::default(),
                }
            })
            .collect()
    }

    /// The icons of `symbols`, their missing images asked of `provider` and handed to `add` (the map's images) on
    /// the way. Without a provider nothing is asked and the symbols have no icon
    pub fn resolve(
        &mut self,
        symbols: &[Symbol],
        size: Option<f64>,
        provider: Option<&mut dyn SymbolImageProvider>,
        add: &mut dyn FnMut(&Request, &SymbolImage),
    ) -> Vec<Icon> {
        if let Some(provider) = provider {
            for request in self.missing(symbols, size) {
                let image = provider.symbol_image(&request.sidc, request.size, &request.fields);

                if let Some(image) = &image {
                    add(&request, image);
                }
                self.keep(
                    &request.key,
                    image.map(|i| (i.width, i.height, i.anchor[0], i.anchor[1])),
                );
            }
        }

        self.icons(symbols, size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A provider drawing every code but `unknown`, counting what it is asked
    struct Squares {
        asked: Vec<String>,
    }

    impl SymbolImageProvider for Squares {
        fn symbol_image(&mut self, sidc: &str, size: f64, fields: &str) -> Option<SymbolImage> {
            self.asked.push(format!("{sidc} {size} {fields}"));

            (sidc != "unknown").then(|| SymbolImage {
                width: 80,
                height: 60,
                anchor: [30.0, 50.0],
                rgba: vec![0; 80 * 60 * 4],
            })
        }
    }

    fn symbol(sidc: &str, name: Option<&str>) -> Symbol {
        let fields = name.map_or_else(
            || "{}".to_owned(),
            |name| format!(r#"{{"uniqueDesignation":"{name}"}}"#),
        );

        Symbol {
            sidc: sidc.to_owned(),
            fields,
        }
    }

    #[test]
    fn a_symbol_is_asked_once_at_twice_its_size_and_offset_to_its_anchor() {
        let mut images = SymbolImages::default();
        let mut provider = Squares { asked: Vec::new() };
        let mut added = Vec::new();
        let symbols = [
            symbol("SFGPUCI----D---", Some("A")),
            symbol("SFGPUCI----D---", Some("A")),
            symbol("SFGPUCI----D---", None),
        ];

        let icons = images.resolve(&symbols, None, Some(&mut provider), &mut |request, image| {
            added.push((request.key.clone(), request.pixel_ratio, image.width));
        });
        let again = images.resolve(&symbols, None, Some(&mut provider), &mut |_, _| {
            panic!("an image kept is not added again")
        });

        assert_eq!(
            provider.asked,
            [
                r#"SFGPUCI----D--- 60 {"uniqueDesignation":"A"}"#,
                "SFGPUCI----D--- 60 {}"
            ]
        );
        assert_eq!(added.len(), 2);
        assert_eq!(added[0].1, 2.0);
        assert_eq!(icons[0].image, added[0].0);
        assert_eq!(icons[0], icons[1]);
        assert_ne!(icons[0].image, icons[2].image);
        // 80 × 60 pixels anchored at (30, 50): 10 right and 20 up of its center, halved to CSS pixels
        assert_eq!(icons[0].offset, [5.0, -10.0]);
        assert_eq!(again, icons);
    }

    #[test]
    fn a_symbol_the_provider_does_not_draw_has_no_icon_and_is_not_asked_again() {
        let mut images = SymbolImages::default();
        let mut provider = Squares { asked: Vec::new() };
        let symbols = [symbol("unknown", None)];

        let icons = images.resolve(&symbols, Some(20.0), Some(&mut provider), &mut |_, _| {});
        let _ = images.resolve(&symbols, Some(20.0), Some(&mut provider), &mut |_, _| {});

        assert_eq!(icons, [Icon::default()]);
        assert_eq!(provider.asked, ["unknown 40 {}"]);
    }

    #[test]
    fn a_symbol_without_a_code_has_no_icon_and_is_not_asked() {
        let mut images = SymbolImages::default();
        let mut provider = Squares { asked: Vec::new() };
        let symbols = [symbol("", Some("A")), symbol("SFGPUCI----D---", None)];

        let icons = images.resolve(&symbols, None, Some(&mut provider), &mut |_, _| {});

        assert_eq!(icons[0], Icon::default());
        assert_ne!(icons[1].image, "");
        assert_eq!(provider.asked, ["SFGPUCI----D--- 60 {}"]);
    }

    #[test]
    fn without_a_provider_the_symbols_have_no_icon_until_one_is_given() {
        let mut images = SymbolImages::default();
        let mut provider = Squares { asked: Vec::new() };
        let symbols = [symbol("SFGPUCI----D---", None)];

        let none = images.resolve(&symbols, None, None, &mut |_, _| {});
        let some = images.resolve(&symbols, None, Some(&mut provider), &mut |_, _| {});

        assert_eq!(none, [Icon::default()]);
        assert_ne!(some[0].image, "");
    }
}
