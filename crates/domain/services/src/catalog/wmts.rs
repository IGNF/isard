//! A WMTS's capabilities (OGC 07-057r7): its layers, their formats, styles, extent and tile matrix sets with their
//! limits, and those sets' matrices, as the document says them. Read as it streams (no tree built): a few milliseconds
//! for the Géoplateforme's 3 MB. Element names are read without their namespace prefix (`ows:Identifier` is
//! `Identifier`), and an end tag that does not match is taken as the end of the element open, as browsers read
//! HTML: a document a little malformed still gives its layers.

use crate::{ServiceError, get, unreadable};
use isard_system::Fetch;
use quick_xml::Reader;
use quick_xml::events::Event;
use serde::Serialize;

/// A WMTS's capabilities: its layers, and the tile matrix sets they are in
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(isard_api, api(record, module = "services"))]
pub struct WmtsCapabilities {
    /// Its layers, in the document's order
    pub layers: Vec<WmtsLayer>,
    /// Its tile matrix sets, in the document's order
    pub matrix_sets: Vec<WmtsMatrixSet>,
}

/// A layer of a WMTS
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(isard_api, api(record, module = "services"))]
pub struct WmtsLayer {
    /// Its name in the requests (`ORTHOIMAGERY.ORTHOPHOTOS`)
    pub identifier: String,
    /// Its title, for people
    pub title: String,
    /// The image formats it is served in (`image/jpeg`)
    pub formats: Vec<String>,
    /// Its styles' identifiers (`normal`)
    pub styles: Vec<String>,
    /// Its extent: west, south, east, north (degrees), when it says
    #[cfg_attr(
        isard_api,
        api(ts = "[west: number, south: number, east: number, north: number] | undefined")
    )]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounds: Option<[f64; 4]>,
    /// The tile matrix sets it is served in, with its limits in each
    pub links: Vec<WmtsMatrixSetLink>,
}

/// A layer's tile matrix set, and the tiles it has in it
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(isard_api, api(record, module = "services"))]
pub struct WmtsMatrixSetLink {
    /// The set's identifier
    pub matrix_set: String,
    /// The tiles it has, matrix by matrix; none: every tile of every matrix
    pub limits: Vec<WmtsMatrixLimits>,
}

/// The tiles a layer has in a matrix: columns and rows, inclusive
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(isard_api, api(record, module = "services"))]
pub struct WmtsMatrixLimits {
    /// The matrix's identifier
    pub matrix: String,
    /// Its first column
    pub min_col: f64,
    /// Its first row
    pub min_row: f64,
    /// Its last column
    pub max_col: f64,
    /// Its last row
    pub max_row: f64,
}

/// A tile matrix set: a pyramid of matrices in a CRS
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(isard_api, api(record, module = "services"))]
pub struct WmtsMatrixSet {
    /// Its name in the requests (`PM`, `2154_10cm_6_20`)
    pub identifier: String,
    /// Its CRS as the document names it (`EPSG:2154`, `urn:ogc:def:crs:EPSG::3857`)
    pub crs: String,
    /// Its matrices, in the document's order
    pub matrices: Vec<WmtsMatrix>,
}

/// A matrix of a tile matrix set
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(isard_api, api(record, module = "services"))]
pub struct WmtsMatrix {
    /// Its name in the requests (`{z}`)
    pub identifier: String,
    /// Its scale denominator, at the standard pixel of 0.28 mm
    pub scale_denominator: f64,
    /// Its top left corner, in the CRS's axis order (EPSG:4326's latitude first)
    #[cfg_attr(isard_api, api(ts = "[number, number]"))]
    pub top_left: [f64; 2],
    /// Its tiles' width and height, pixels, when it says
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tile_width: Option<f64>,
    /// Its tiles' height, pixels, when it says
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tile_height: Option<f64>,
    /// Its columns, when it says
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matrix_width: Option<f64>,
    /// Its rows, when it says
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matrix_height: Option<f64>,
}

/// The capabilities at `url` (its `GetCapabilities` request)
///
/// # Errors
///
/// The request failed, nothing is there, or the document is not XML
pub async fn capabilities<F: Fetch<Body = Vec<u8>>>(fetch: &F, url: &str) -> Result<WmtsCapabilities, ServiceError> {
    let body = get(fetch, url)
        .await?
        .ok_or_else(|| ServiceError::Missing { url: url.to_owned() })?;

    read(&body).map_err(|why| unreadable(url, &why))
}

/// The elements read, by their name without prefix; the others are `Other`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tag {
    Contents,
    Layer,
    Identifier,
    Title,
    Format,
    Style,
    Wgs84BoundingBox,
    LowerCorner,
    UpperCorner,
    TileMatrixSetLink,
    TileMatrixSet,
    TileMatrixSetLimits,
    TileMatrixLimits,
    TileMatrix,
    MinTileRow,
    MaxTileRow,
    MinTileCol,
    MaxTileCol,
    SupportedCrs,
    ScaleDenominator,
    TopLeftCorner,
    TileWidth,
    TileHeight,
    MatrixWidth,
    MatrixHeight,
    Other,
}

impl Tag {
    fn of(local_name: &[u8]) -> Self {
        match local_name {
            b"Contents" => Self::Contents,
            b"Layer" => Self::Layer,
            b"Identifier" => Self::Identifier,
            b"Title" => Self::Title,
            b"Format" => Self::Format,
            b"Style" => Self::Style,
            b"WGS84BoundingBox" => Self::Wgs84BoundingBox,
            b"LowerCorner" => Self::LowerCorner,
            b"UpperCorner" => Self::UpperCorner,
            b"TileMatrixSetLink" => Self::TileMatrixSetLink,
            b"TileMatrixSet" => Self::TileMatrixSet,
            b"TileMatrixSetLimits" => Self::TileMatrixSetLimits,
            b"TileMatrixLimits" => Self::TileMatrixLimits,
            b"TileMatrix" => Self::TileMatrix,
            b"MinTileRow" => Self::MinTileRow,
            b"MaxTileRow" => Self::MaxTileRow,
            b"MinTileCol" => Self::MinTileCol,
            b"MaxTileCol" => Self::MaxTileCol,
            b"SupportedCRS" => Self::SupportedCrs,
            b"ScaleDenominator" => Self::ScaleDenominator,
            b"TopLeftCorner" => Self::TopLeftCorner,
            b"TileWidth" => Self::TileWidth,
            b"TileHeight" => Self::TileHeight,
            b"MatrixWidth" => Self::MatrixWidth,
            b"MatrixHeight" => Self::MatrixHeight,
            _ => Self::Other,
        }
    }
}

/// Reads up to the document's root and into it
///
/// # Errors
///
/// It is not `Capabilities`: what the document says instead
fn capabilities_root(reader: &mut Reader<&[u8]>) -> Result<(), String> {
    let root = loop {
        match reader.read_event().map_err(|e| e.to_string())? {
            Event::Start(e) | Event::Empty(e) => break String::from_utf8_lossy(e.local_name().as_ref()).into_owned(),
            Event::Eof => return Err("no XML element: not WMTS capabilities".to_owned()),
            _ => {}
        }
    };

    if root == "Capabilities" {
        return Ok(());
    }

    let mut says = String::new();

    if root == "ExceptionReport" {
        loop {
            match reader.read_event().map_err(|e| e.to_string())? {
                Event::Eof => break,
                event => {
                    if let Some(text) = isard_graphic_engine::formats::xml::text(&event)? {
                        says.push_str(&text);
                    }
                }
            }
        }
    }

    Err(format!("not WMTS capabilities but `{root}`: {}", says.trim()))
}

/// The capabilities of a WMTS document
///
/// # Errors
///
/// The document is not XML (a tag not closed, its text not UTF-8), or not capabilities (an exception report, whose
/// message is given; a web page)
pub fn read(xml: &[u8]) -> Result<WmtsCapabilities, String> {
    let mut reader = Reader::from_reader(xml);

    reader.config_mut().check_end_names = false;

    let mut reading = Reading::default();

    capabilities_root(&mut reader)?;

    loop {
        match reader.read_event().map_err(|e| e.to_string())? {
            Event::Start(e) => reading.open(Tag::of(e.local_name().as_ref())),
            Event::Empty(e) => {
                reading.open(Tag::of(e.local_name().as_ref()));
                reading.close();
            }
            Event::End(_) => reading.close(),
            Event::Eof => break,
            other => {
                if let Some(text) = isard_graphic_engine::formats::xml::text(&other)? {
                    reading.text.push_str(&text);
                }
            }
        }
    }

    Ok(reading.capabilities)
}

/// What is being read: the elements open, the text of the one open, the layer, link, limits, set and matrix being
/// read, and what is read so far
#[derive(Default)]
struct Reading {
    path: Vec<Tag>,
    text: String,
    layer: Option<WmtsLayer>,
    corners: [Option<[f64; 2]>; 2],
    link: Option<WmtsMatrixSetLink>,
    limits: Option<WmtsMatrixLimits>,
    set: Option<WmtsMatrixSet>,
    matrix: Option<WmtsMatrix>,
    capabilities: WmtsCapabilities,
}

impl Reading {
    /// The element `n` levels above the one open (0: its parent)
    fn above(&self, n: usize) -> Tag {
        self.path.len().checked_sub(n + 1).map_or(Tag::Other, |i| self.path[i])
    }

    fn open(&mut self, tag: Tag) {
        let parent = self.path.last().copied().unwrap_or(Tag::Other);

        match (parent, tag) {
            (Tag::Contents, Tag::Layer) => self.layer = Some(WmtsLayer::default()),
            (Tag::Layer, Tag::TileMatrixSetLink) => self.link = Some(WmtsMatrixSetLink::default()),
            (Tag::TileMatrixSetLimits, Tag::TileMatrixLimits) => self.limits = Some(WmtsMatrixLimits::default()),
            (Tag::Contents, Tag::TileMatrixSet) => self.set = Some(WmtsMatrixSet::default()),
            (Tag::TileMatrixSet, Tag::TileMatrix) if self.set.is_some() => self.matrix = Some(WmtsMatrix::default()),
            (Tag::Layer, Tag::Wgs84BoundingBox) => self.corners = [None, None],
            _ => {}
        }
        self.path.push(tag);
        self.text.clear();
    }

    fn close(&mut self) {
        let Some(tag) = self.path.pop() else { return };
        let parent = self.above(0);
        let text = std::mem::take(&mut self.text);
        let text = text.trim();

        match (parent, tag) {
            (Tag::Contents, Tag::Layer) => self.capabilities.layers.extend(self.layer.take()),
            (Tag::Contents, Tag::TileMatrixSet) => self.capabilities.matrix_sets.extend(self.set.take()),
            (Tag::Layer, _) => self.close_in_layer(tag, text),
            (Tag::Style, Tag::Identifier) if self.above(1) == Tag::Layer => {
                if let Some(layer) = &mut self.layer {
                    layer.styles.push(text.to_owned());
                }
            }
            (Tag::Wgs84BoundingBox, Tag::LowerCorner) => self.corners[0] = pair(text),
            (Tag::Wgs84BoundingBox, Tag::UpperCorner) => self.corners[1] = pair(text),
            (Tag::TileMatrixSetLink, Tag::TileMatrixSet) => {
                if let Some(link) = &mut self.link {
                    text.clone_into(&mut link.matrix_set);
                }
            }
            (Tag::TileMatrixSetLimits, Tag::TileMatrixLimits) => {
                if let (Some(link), Some(limits)) = (&mut self.link, self.limits.take()) {
                    link.limits.push(limits);
                }
            }
            (Tag::TileMatrixLimits, _) => self.close_in_limits(tag, text),
            (Tag::TileMatrixSet, Tag::TileMatrix) => {
                if let (Some(set), Some(matrix)) = (&mut self.set, self.matrix.take()) {
                    set.matrices.push(matrix);
                }
            }
            (Tag::TileMatrixSet, Tag::Identifier) => {
                if let Some(set) = &mut self.set {
                    text.clone_into(&mut set.identifier);
                }
            }
            (Tag::TileMatrixSet, Tag::SupportedCrs) => {
                if let Some(set) = &mut self.set {
                    text.clone_into(&mut set.crs);
                }
            }
            (Tag::TileMatrix, _) => self.close_in_matrix(tag, text),
            _ => {}
        }
    }

    /// An element of a layer closed
    fn close_in_layer(&mut self, tag: Tag, text: &str) {
        let Some(layer) = &mut self.layer else { return };

        match tag {
            Tag::Identifier => text.clone_into(&mut layer.identifier),
            Tag::Title => text.clone_into(&mut layer.title),
            Tag::Format => layer.formats.push(text.to_owned()),
            Tag::TileMatrixSetLink => layer.links.extend(self.link.take()),
            Tag::Wgs84BoundingBox => {
                if let [Some([west, south]), Some([east, north])] = self.corners {
                    layer.bounds = Some([west, south, east, north]);
                }
            }
            _ => {}
        }
    }

    /// An element of a matrix's limits closed
    fn close_in_limits(&mut self, tag: Tag, text: &str) {
        let Some(limits) = &mut self.limits else { return };
        let value = || number(text);

        match tag {
            Tag::TileMatrix => text.clone_into(&mut limits.matrix),
            Tag::MinTileCol => limits.min_col = value(),
            Tag::MinTileRow => limits.min_row = value(),
            Tag::MaxTileCol => limits.max_col = value(),
            Tag::MaxTileRow => limits.max_row = value(),
            _ => {}
        }
    }

    /// An element of a matrix closed
    fn close_in_matrix(&mut self, tag: Tag, text: &str) {
        let Some(matrix) = &mut self.matrix else { return };

        match tag {
            Tag::Identifier => text.clone_into(&mut matrix.identifier),
            Tag::ScaleDenominator => matrix.scale_denominator = number(text),
            Tag::TopLeftCorner => matrix.top_left = pair(text).unwrap_or([f64::NAN; 2]),
            Tag::TileWidth => matrix.tile_width = Some(number(text)),
            Tag::TileHeight => matrix.tile_height = Some(number(text)),
            Tag::MatrixWidth => matrix.matrix_width = Some(number(text)),
            Tag::MatrixHeight => matrix.matrix_height = Some(number(text)),
            _ => {}
        }
    }
}

/// A number as written, NaN for anything else (as JavaScript's `Number`)
fn number(text: &str) -> f64 {
    text.parse().unwrap_or(f64::NAN)
}

/// Two numbers separated by spaces (a corner)
fn pair(text: &str) -> Option<[f64; 2]> {
    let mut numbers = text.split_whitespace().map(number);

    Some([numbers.next()?, numbers.next()?])
}

#[cfg(test)]
mod tests {
    use super::*;

    const WMTS: &str = r#"<?xml version="1.0"?>
      <Capabilities xmlns="http://www.opengis.net/wmts/1.0" xmlns:ows="http://www.opengis.net/ows/1.1"><Contents>
        <Layer><ows:Title>A &amp; B</ows:Title><ows:Identifier>a</ows:Identifier>
          <Style isDefault="true"><ows:Identifier>normal</ows:Identifier></Style><Format>image/png</Format>
          <TileMatrixSetLink><TileMatrixSet>q</TileMatrixSet></TileMatrixSetLink></Layer>
        <TileMatrixSet><ows:Identifier>q</ows:Identifier><ows:SupportedCRS>urn:ogc:def:crs:EPSG::4326</ows:SupportedCRS>
          <TileMatrix><ows:Identifier>0</ows:Identifier><ScaleDenominator>279541132.0143588675418869</ScaleDenominator>
            <TopLeftCorner>90 -180</TopLeftCorner><TileWidth>256</TileWidth><TileHeight>256</TileHeight>
            <MatrixWidth>2</MatrixWidth><MatrixHeight>1</MatrixHeight></TileMatrix>
        </TileMatrixSet></Contents></Capabilities>"#;

    #[test]
    fn a_layer_and_its_set_as_written() {
        let capabilities = read(WMTS.as_bytes()).unwrap();
        let [layer] = &capabilities.layers[..] else {
            panic!("one layer")
        };
        let [set] = &capabilities.matrix_sets[..] else {
            panic!("one set")
        };

        assert_eq!(layer.identifier, "a");
        // An entity decoded; the style's identifier not taken for the layer's
        assert_eq!(layer.title, "A & B");
        assert_eq!(layer.styles, ["normal"]);
        assert_eq!(layer.formats, ["image/png"]);
        assert_eq!(layer.bounds, None);
        assert_eq!(layer.links[0].matrix_set, "q");
        assert_eq!(layer.links[0].limits, []);
        assert_eq!(set.identifier, "q");
        assert_eq!(set.crs, "urn:ogc:def:crs:EPSG::4326");
        assert_eq!(set.matrices[0].identifier, "0");
        assert_eq!(set.matrices[0].top_left, [90.0, -180.0]);
        assert_eq!(set.matrices[0].matrix_width, Some(2.0));
    }

    #[test]
    fn not_xml_is_an_error_and_no_contents_no_layer() {
        assert!(read(b"<Capabilities><b></Capabilities>").is_ok_and(|c| c.layers.is_empty()));
        assert!(read(b"<Capabilities><b></Capabilities").is_err());
    }

    #[test]
    fn another_document_is_refused_with_what_the_server_says() {
        let report = br#"<?xml version="1.0"?><ows:ExceptionReport xmlns:ows="http://www.opengis.net/ows/1.1">
            <ows:Exception exceptionCode="NoApplicableCode"><ows:ExceptionText>The key has expired</ows:ExceptionText>
            </ows:Exception></ows:ExceptionReport>"#;

        assert!(read(report).is_err_and(|why| why.contains("The key has expired")));
        assert!(read(b"<html>503</html>").is_err());
        assert!(read(b"").is_err());
    }
}
