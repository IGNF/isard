//! Files damaged or made to stop the application that opens them: each gives an error at once, never a panic, an endless
//! loop or memory out of proportion with its size. Each file is small and built here, by the rule of its format it
//! breaks.

#![cfg(all(feature = "animation", feature = "ktx2"))]

use glam::DMat4;
use isard_graphic_engine::formats::bytes::ReadBytes;
use isard_graphic_engine::formats::collada;
use isard_graphic_engine::formats::gltf::{Mesh, write_glb};
use isard_graphic_engine::formats::ktx2::{self, Formats};
use isard_graphic_engine::formats::nitf::{Error, File};
use isard_graphic_engine::formats::sqlite::{SqlRow, SqlValue, SqliteFile};
use std::collections::HashMap;
use std::fmt::Write;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

// glTF

#[test]
fn an_empty_accessor_past_its_view_is_an_error() {
    let read = |offset: usize| {
        let json = format!(
            r#"{{"asset":{{"version":"2.0"}},"buffers":[{{"byteLength":12}}],
            "bufferViews":[{{"buffer":0,"byteLength":12}}],
            "accessors":[{{"bufferView":0,"byteOffset":{offset},"componentType":5126,"count":0,"type":"VEC3"}}],
            "meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}}}}]}}],"nodes":[{{"mesh":0}}]}}"#
        );

        Mesh::from_glb(&write_glb(&json, &[0; 12]), &DMat4::IDENTITY).err()
    };

    // The same file with the accessor inside its view is read
    assert_eq!(read(0), None);
    assert_eq!(read(1000).as_deref(), Some("accessor out of its buffer view"));
}

#[test]
fn a_node_out_of_an_animated_file_is_an_error() {
    let read = |node: &str| {
        let json = format!(
            r#"{{"asset":{{"version":"2.0"}},"animations":[{{}}],"nodes":[{{}}],"scenes":[{{"nodes":[{node}]}}]}}"#
        );

        Mesh::from_glb(&write_glb(&json, &[]), &DMat4::IDENTITY).err()
    };

    // The same file whose scene names its one node is read
    assert_eq!(read("0"), None);
    for node in ["7", "18446744073709551615"] {
        assert_eq!(read(node).as_deref(), Some("glTF node out of the file"), "node {node}");
    }
}

#[test]
fn images_naming_the_same_bytes_are_not_copied_past_the_bound() {
    // A thousand images of the same megabyte, each used by a triangle
    let list = |item: &dyn Fn(usize) -> String| (0..1000).map(item).collect::<Vec<_>>().join(",");
    let json = format!(
        r#"{{"asset":{{"version":"2.0"}},"buffers":[{{"byteLength":1048576}}],
        "bufferViews":[{{"buffer":0,"byteLength":36}},{}],
        "accessors":[{{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}}],
        "images":[{}],"textures":[{}],"materials":[{}],"meshes":[{{"primitives":[{}]}}],"nodes":[{{"mesh":0}}]}}"#,
        list(&|_| r#"{"buffer":0,"byteLength":1048576}"#.to_owned()),
        list(&|i| format!(r#"{{"bufferView":{},"mimeType":"image/png"}}"#, i + 1)),
        list(&|i| format!(r#"{{"source":{i}}}"#)),
        list(&|i| format!(r#"{{"pbrMetallicRoughness":{{"baseColorTexture":{{"index":{i}}}}}}}"#)),
        list(&|i| format!(r#"{{"attributes":{{"POSITION":0}},"material":{i}}}"#)),
    );
    let mesh = Mesh::from_glb(&write_glb(&json, &vec![0; 1 << 20]), &DMat4::IDENTITY).expect("a file that is read");
    let bytes: usize = mesh.images.iter().map(|(bytes, _)| bytes.len()).sum();
    let textured = mesh.primitives.iter().filter(|p| p.image.is_some()).count();

    // Every triangle is there: those of the images within the bound with theirs, the others without
    assert_eq!(mesh.primitives.len(), 1000);
    assert!(bytes > 0 && bytes <= 1 << 28, "{bytes} bytes");
    assert_eq!(textured, bytes >> 20);
}

// COLLADA

/// A COLLADA document of `nodes`, in its library of nodes, whose scene instances the node `n0`; its triangle `t`
fn collada_document(nodes: &str, offset: &str) -> String {
    format!(
        r##"<COLLADA><library_geometries><geometry id="t"><mesh>
        <source id="p"><float_array>0 0 0 1 0 0 0 1 0</float_array></source>
        <vertices id="v"><input semantic="POSITION" source="#p"/></vertices>
        <triangles count="1"><input semantic="VERTEX" source="#v" offset="{offset}"/><p>0 1 2</p></triangles>
        </mesh></geometry></library_geometries><library_nodes>{nodes}</library_nodes>
        <library_visual_scenes><visual_scene><node><instance_node url="#n0"/></node></visual_scene></library_visual_scenes>
        </COLLADA>"##
    )
}

#[test]
fn nodes_that_double_at_each_level_are_an_error() {
    let mut nodes = String::new();

    for level in 0..60 {
        let next = level + 1;

        write!(
            nodes,
            r##"<node id="n{level}"><instance_node url="#n{next}"/><instance_node url="#n{next}"/></node>"##
        )
        .expect("a string");
    }
    nodes.push_str(r##"<node id="n60"><instance_geometry url="#t"/></node>"##);

    assert!(
        collada::decode(
            collada_document(&nodes, "0").as_bytes(),
            &HashMap::new(),
            &DMat4::IDENTITY
        )
        .is_err()
    );
}

#[test]
fn an_input_offset_past_the_numbers_is_no_triangle() {
    let node = r##"<node id="n0"><instance_geometry url="#t"/></node>"##;
    let read = |offset: &str| {
        collada::decode(
            collada_document(node, offset).as_bytes(),
            &HashMap::new(),
            &DMat4::IDENTITY,
        )
        .map(|mesh| mesh.primitives.len())
    };

    assert_eq!(read("0"), Ok(1));
    assert!(read("18446744073709551615").is_err());
}

#[test]
fn a_transparency_is_read_by_its_mode() {
    // COLLADA 1.4.1, "Determining Transparency": white and 0 are opaque by RGB_ZERO, transparent by A_ONE
    let alpha = |transparent: &str, transparency: &str| {
        let node = r##"<node id="n0"><instance_geometry url="#t"/></node>"##;
        let document = collada_document(node, "0")
            .replace(r#"<triangles count="1">"#, r#"<triangles count="1" material="m">"#)
            .replace(
                "<library_nodes>",
                &format!(
                    r##"<library_materials><material id="m"><instance_effect url="#e"/></material></library_materials>
                    <library_effects><effect id="e"><profile_COMMON><technique><lambert>
                    <diffuse><color>1 0 0 1</color></diffuse>{transparent}
                    <transparency><float>{transparency}</float></transparency>
                    </lambert></technique></profile_COMMON></effect></library_effects><library_nodes>"##
                ),
            );

        collada::decode(document.as_bytes(), &HashMap::new(), &DMat4::IDENTITY)
            .expect("a document")
            .primitives[0]
            .color[3]
    };
    let white = |mode: &str| format!(r#"<transparent opaque="{mode}"><color>1 1 1 1</color></transparent>"#);

    assert!((alpha(&white("RGB_ZERO"), "0") - 1.0).abs() < 1e-6);
    assert!((alpha(&white("RGB_ZERO"), "0.25") - 0.75).abs() < 1e-6);
    assert!((alpha(&white("A_ONE"), "0.25") - 0.25).abs() < 1e-6);
    assert!((alpha("", "0.25") - 0.25).abs() < 1e-6);
}

// KTX2

/// The first KTX2 image of the test tile
fn ktx2_image() -> Vec<u8> {
    let tile = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/data/lille_ktx2.glb")).expect("the test tile");
    let start = tile
        .windows(8)
        .position(|w| w == b"\xABKTX 20\xBB")
        .expect("a KTX2 image");

    // To the end of the tile: what follows an image is not its own
    tile[start..].to_vec()
}

#[test]
fn a_ktx2_image_of_sizes_past_its_bytes_is_an_error() {
    let image = ktx2_image();
    let with = |at: usize, bytes: &[u8]| {
        let mut damaged = image.clone();

        damaged[at..at + bytes.len()].copy_from_slice(bytes);

        ktx2::transcode(&damaged, Formats::default())
    };

    assert!(ktx2::transcode(&image, Formats::default()).is_ok());
    // A width of 2^31, the global data at the end of the address space, a level there too
    assert!(with(20, &(1u32 << 31).to_le_bytes()).is_err());
    assert!(with(64, &(u64::MAX - 10).to_le_bytes()).is_err());
    assert!(with(80, &(u64::MAX - 10).to_le_bytes()).is_err());
    // Zstandard, its first level said to inflate to 2^62 bytes
    let mut damaged = image.clone();

    damaged[44..48].copy_from_slice(&2u32.to_le_bytes());
    damaged[96..104].copy_from_slice(&(1u64 << 62).to_le_bytes());
    assert!(ktx2::transcode(&damaged, Formats::default()).is_err());
}

// NITF

/// The test image of three bands, and where its subheader gives its blocks a row
fn nitf_image() -> (Vec<u8>, usize) {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../tests/fixtures/nitf/rgb.ntf");
    let bytes = std::fs::read(path).expect("the test image");
    // No comment, no compression, three bands of 13 bytes each, then ISYNC and IMODE
    let at = bytes.windows(4).position(|w| w == b"0NC3").expect("the compression") + 4 + 3 * 13 + 2;

    (bytes, at)
}

#[test]
fn a_nitf_image_of_more_blocks_than_bytes_is_an_error() {
    let (mut bytes, at) = nitf_image();

    assert!(File::parse(&bytes).is_ok());
    bytes[at..at + 8].copy_from_slice(b"99999999");
    assert_eq!(File::parse(&bytes).err(), Some(Error::Truncated));
}

#[test]
fn a_nitf_block_larger_than_the_file_is_not_read() {
    let (mut bytes, at) = nitf_image();

    // Its rows and its columns come before its type of pixels: one block, as large as the image (a size of 0)
    let size = bytes.windows(3).position(|w| w == b"INT").expect("the type of pixels") - 16;

    bytes[size..size + 16].copy_from_slice(b"9999999999999999");
    bytes[at..at + 16].copy_from_slice(b"0001000100000000");

    let file = File::parse(&bytes).expect("its headers are whole");

    assert_eq!(file.images[0].as_ref().expect("an image").block_pixels(&bytes, 0), None);
}

#[test]
fn a_nitf_image_whose_data_is_said_longer_than_the_file_is_looked_for_in_the_file_alone() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../tests/fixtures/nitf/jpeg.ntf");
    let mut bytes = std::fs::read(path).expect("the test image");

    // The length of the first image's data, in ten digits, then a file cut within its last JPEG image
    bytes[369..379].copy_from_slice(b"9999999999");
    bytes.truncate(bytes.len() - 100);

    let file = File::parse(&bytes).expect("its headers are whole");
    let image = file.images[0].as_ref().expect("an image");

    // What bounds the search: without it, ten thousand million places are looked at past the file's end
    assert_eq!(image.data_end, bytes.len());
    assert_eq!(image.block_offsets.len(), 2);
    assert!(image.block_pixels(&bytes, 0).is_some(), "the first block, whole");
}

#[test]
fn a_nitf_jpeg_block_whose_height_comes_after_its_image_has_no_pixels() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../tests/fixtures/nitf/jpeg.ntf");
    let mut bytes = std::fs::read(path).expect("the test image");
    let file = File::parse(&bytes).expect("a whole file");
    let image = file.images[0].as_ref().expect("an image");
    // The frame's header (SOF0): its marker, its length on two bytes, its precision, its height on two bytes
    let frame = bytes
        .windows(2)
        .position(|two| two == [0xff, 0xc0])
        .expect("a baseline JPEG");

    assert!(image.block_pixels(&bytes, 0).is_some());

    let height = [bytes[frame + 5], bytes[frame + 6]];
    let end = frame
        + bytes[frame..]
            .windows(2)
            .position(|two| two == [0xff, 0xd9])
            .expect("its end");

    // No height in the header, but in a DNL marker once the image is over
    bytes[frame + 5..frame + 7].fill(0);
    bytes.splice(end..end, [0xff, 0xdc, 0, 4, height[0], height[1]]);
    assert_eq!(image.block_pixels(&bytes, 0), None);
}

#[test]
fn nsif_is_read_as_nitf_and_a_version_not_read_is_named() {
    let (bytes, _) = nitf_image();
    let named = |name: &[u8; 9]| {
        let mut bytes = bytes.clone();

        bytes[..9].copy_from_slice(name);

        File::parse(&bytes).map(|file| file.images[0].as_ref().expect("an image").block_pixels(&bytes, 0))
    };

    // STANAG 4545: the same format under its own name
    assert_eq!(named(b"NSIF01.00"), named(b"NITF02.10"));
    assert_eq!(named(b"NITF01.10").err(), Some(Error::Version("01.10".to_owned())));
}

// SQLite

/// A file in memory
struct Bytes(Vec<u8>);

impl ReadBytes for Bytes {
    #[expect(clippy::unused_async_trait_impl, reason = "read at once")]
    async fn read_bytes(&self, offset: u64, length: u64) -> Result<Vec<u8>, String> {
        let start = (offset as usize).min(self.0.len());
        let end = start.saturating_add(length as usize).min(self.0.len());

        Ok(self.0[start..end].to_vec())
    }
}

/// The result of a future that waits on nothing
fn now<T>(future: impl Future<Output = T>) -> T {
    match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("reading memory waits on nothing"),
    }
}

/// A number as `SQLite` writes it, of at most 63 bits: seven bits a byte, all but the last marked
fn varint(n: u64) -> Vec<u8> {
    let groups = (1..9).find(|&groups| n < 1 << (7 * groups)).unwrap_or(9);

    if groups == 9 {
        // The ninth byte holds eight bits
        let mut out: Vec<u8> = (0..8).map(|i| 0x80 | (n >> (57 - 7 * i)) as u8 & 0x7F).collect();

        out.push(n as u8);

        return out;
    }

    (0..groups)
        .rev()
        .map(|i| (n >> (7 * i)) as u8 & 0x7F | if i > 0 { 0x80 } else { 0 })
        .collect()
}

/// A page of 512 bytes, its header at `at` (100 on the first page): of `kind`, its cells, and its last child for an
/// interior one
fn page(at: usize, kind: u8, cells: &[Vec<u8>], last_child: Option<u32>) -> Vec<u8> {
    let mut page = vec![0; 512];
    let mut content = page.len();
    let pointers = at + if last_child.is_some() { 12 } else { 8 };

    for (i, cell) in cells.iter().enumerate() {
        content -= cell.len();
        page[content..content + cell.len()].copy_from_slice(cell);
        page[pointers + 2 * i..pointers + 2 * i + 2].copy_from_slice(&(content as u16).to_be_bytes());
    }
    page[at] = kind;
    page[at + 3..at + 5].copy_from_slice(&(cells.len() as u16).to_be_bytes());
    page[at + 5..at + 7].copy_from_slice(&(content as u16).to_be_bytes());
    if let Some(child) = last_child {
        page[at + 8..at + 12].copy_from_slice(&child.to_be_bytes());
    }

    page
}

/// A row of a leaf page: its payload's size as `size` says it, its id, its payload
fn row(size: u64, payload: &[u8]) -> Vec<u8> {
    [varint(size), varint(1), payload.to_vec()].concat()
}

/// A database of one table `t`, made by `sql`, whose tree's root is `root` (page 2)
fn database(sql: &str, root: &[u8]) -> Vec<u8> {
    // Texts of 5, 1 and 1 bytes, an integer of a byte, the text of the statement
    let types = [vec![23, 15, 15, 1], varint(13 + 2 * sql.len() as u64)].concat();
    let payload = [
        &[types.len() as u8 + 1],
        types.as_slice(),
        b"tablett\x02",
        sql.as_bytes(),
    ]
    .concat();
    let mut first = page(100, 13, &[row(payload.len() as u64, &payload)], None);

    first[..16].copy_from_slice(b"SQLite format 3\0");
    first[16..24].copy_from_slice(&[2, 0, 1, 1, 0, 64, 32, 32]);
    first[28..32].copy_from_slice(&2u32.to_be_bytes());
    first[56..60].copy_from_slice(&1u32.to_be_bytes());

    [&first, root].concat()
}

/// The rows of table `t`
fn rows(file: Vec<u8>) -> Result<Vec<SqlRow>, String> {
    let (bytes, file) = (Bytes(file), SqliteFile::new());

    now(async {
        let table = file.table(&bytes, "t").await?.ok_or("no table")?;

        file.rows(&bytes, &table).await
    })
}

const TABLE: &str = "CREATE TABLE t (a)";

/// The database of table `t` whose root is a leaf page of one cell
fn leaf(cell: Vec<u8>) -> Vec<u8> {
    database(TABLE, &page(0, 13, &[cell], None))
}

#[test]
fn a_page_that_is_its_own_child_or_has_none_is_an_error() {
    // The undamaged database: a row of one integer, 5
    assert_eq!(rows(leaf(row(3, &[2, 1, 5]))).map(|rows| rows.len()), Ok(1));
    assert!(rows(database(TABLE, &page(0, 5, &[], Some(0)))).is_err(), "page 0");
    assert!(rows(database(TABLE, &page(0, 5, &[], Some(2)))).is_err(), "itself");
}

#[test]
fn a_record_whose_header_is_longer_than_itself_is_an_error() {
    let payload = [varint((1 << 60) + 1), vec![0]].concat();

    assert!(rows(leaf(row(payload.len() as u64, &payload))).is_err());
}

#[test]
fn a_value_longer_than_the_file_is_an_error() {
    assert!(rows(leaf(row(1 << 61, &[2, 1, 5]))).is_err());
}

#[test]
fn a_value_cut_short_is_an_error() {
    // A blob of 997 bytes: its page holds 39 bytes of the 1000 of the row, then the next page's number, 0 for none
    let blob = [&[3], varint(12 + 2 * 997).as_slice(), &[2; 36], &[0; 4]].concat();

    assert!(rows(leaf(row(1000, &blob))).is_err());
}

#[test]
fn a_lookup_in_a_page_that_is_its_own_child_is_an_error() {
    let looked_up = |kind: u8| {
        let (bytes, file) = (Bytes(database(TABLE, &page(0, kind, &[], Some(2)))), SqliteFile::new());

        if kind == 5 {
            now(file.row(&bytes, 2, 1)).map(|_| ())
        } else {
            now(file.find(&bytes, 2, &[SqlValue::Integer(1)])).map(|_| ())
        }
    };

    // An interior page of a table, then of an index
    assert!(looked_up(5).is_err());
    assert!(looked_up(2).is_err());
}

#[test]
fn page_sizes_out_of_the_format_are_errors() {
    let file = database(TABLE, &page(0, 13, &[], None));

    // The size (512 to 65,536, a power of two), then the bytes reserved in each page (480 left at least)
    for (at, value) in [(16, vec![0, 0]), (16, vec![0, 2]), (16, vec![2, 1]), (20, vec![255])] {
        let mut damaged = file.clone();

        damaged[at..at + value.len()].copy_from_slice(&value);
        assert!(rows(damaged).is_err(), "{value:?} at {at}");
    }
}

#[test]
fn a_statement_out_of_order_does_not_stop_the_reader() {
    for sql in ["CREATE TABLE t )(", "CREATE TABLE t (", "", "CREATE TABLE t (\"a"] {
        // Read or refused, never a panic
        let _ = rows(database(sql, &page(0, 13, &[], None)));
    }
}
