# Fuzzing

The parsers that read **downloaded bytes** are fuzzed: a malformed tile, file or page from the network must give an
error, never a panic, a hang or a huge allocation. The polygon triangulation is fuzzed too: the page hands it
arbitrary rings.

```mermaid
flowchart LR
  seeds["seeds/&lt;target&gt;<br/>+ crates' test data"] --> fuzzer
  corpus["corpus/&lt;target&gt;<br/>(grows, cached in CI)"] <--> fuzzer
  fuzzer["cargo fuzz run &lt;target&gt;<br/>libFuzzer + sanitizer"] -->|mutated input| target["fuzz_targets/&lt;target&gt;.rs"]
  target --> crate["isard-layers,<br/>isard-graphic-engine"]
  fuzzer -->|panic, hang, OOM| artifacts["artifacts/&lt;target&gt;/crash-…"]
```

## The targets

| Target | Crate | What it is fed | What runs on it |
|---|---|---|---|
| `decode` | `isard-layers` | a `.b3dm` or `.glb` tile | `draco_requests`, `spz_requests`, `decode` (y-up and z-up, near the origin and in ECEF) |
| `pnts` | `isard-layers` | a `.pnts` tile | `draco_requests`, `decode`, with a stand-in Draco geometry of the right count or not |
| `meshopt` | `isard-graphic-engine` | mode, filter, count, stride, then an `EXT_meshopt_compression` stream | `meshopt::decode` |
| `tileset` | `isard-layers` | a tileset JSON | `Tiles3dSource::read` as the root and under its tiles (external tilesets), implicit tiling expanded, the streaming's traversal over Lille |
| `subtree` | `isard-layers` | the scheme byte, then a subtree file (binary `subt` or JSON) | `Tiles3dSource::read` under a quadtree or octree placeholder, expanded, traversed by the streaming |
| `copc` | `isard-layers` | the bytes of a COPC file | its head (`Copc::parse`), then a hierarchy page under the root of an octree, its nodes placed and traversed |
| `grid` | `isard-layers` | a GRIB2 or NetCDF file | `isard_layers::fields::read` |
| `sog` | `isard-graphic-engine` | a SOG file of splats: a zip of a `meta.json` and lossless WebP images | `sog::decode` |
| `shapes` | `isard-graphic-engine` | polygons as `addFills` and `addExtrusions` get them: points on a grid, ring and polygon offsets unchecked | `shapes::triangulate`, `extrusion::extrude` |
| `mvt` | `isard-layers` | a vector tile or a glyph range, as the workers and the native application read them | `mvt::decode` (every property and point read back), `labels::glyphs::read` |
| `sqlite` | `isard-graphic-engine` | a SQLite file (an MBTiles archive, a GeoPackage) | `SqliteFile`: the schema, the tables' rows, a row by its id, the indexes |
| `tiff` | `isard-graphic-engine` | a GeoTIFF | its head, then the first tiles of its images |
| `nitf` | `isard-graphic-engine` | a NITF file | `nitf::File::parse`, then blocks of its images |
| `collada` | `isard-graphic-engine` | a COLLADA document | `collada::image_paths`, `collada::decode` |
| `ktx2` | `isard-graphic-engine` | a KTX2 image | `ktx2::transcode`, to block formats and to pixels |
| `draco` | `isard-graphic-engine` | a Draco stream | `draco::decode`, as a mesh and as points |

Not fuzzed yet: the exchange formats of the features (`isard-data::features::formats`: GeoJSON, KML, GPX, CSV, Shapefile,
GeoArrow), KLV, IFC, PMTiles' directories, Potree's and EPT's files.

The targets run on 64 bits. The browser has 32: the same workflow runs the readers' tests on `i686`
(`readers-32-bits`), where a sum of two sizes wraps as it does there.

## Running a target

cargo-fuzz needs a nightly toolchain: this folder pins one (`rust-toolchain.toml`) and has a workspace of its own,
apart from the root's.

```sh
cargo install cargo-fuzz                     # once
cd fuzz
cargo fuzz list                              # the targets
cargo fuzz run decode corpus/decode seeds/decode ../crates/domain/layers/data/tiles3d -- -max_total_time=300
cargo fuzz run grid corpus/grid ../crates/domain/layers/data/fields -- -max_total_time=300
cargo fuzz run copc corpus/copc seeds/copc   # the others: their own seeds
cargo fuzz run sog corpus/sog seeds/sog
```

The first folder given is the corpus, which libFuzzer grows. The folders after it are only read: the seeds and the
crates' test files.

On Linux with the musl build of cargo-fuzz (as installed in CI), add `--target x86_64-unknown-linux-gnu`: the
sanitizer refuses a statically linked libc.

## The folders

| Folder | In git | What it holds |
|---|---|---|
| `fuzz_targets/` | yes | one file per target, its doc comment saying what it feeds and what it expects |
| `seeds/<target>/` | yes | the starting inputs: valid files cut small (the Lille tiles' meshopt views, COPC heads and pages…) |
| `corpus/<target>/` | no | the inputs libFuzzer kept as it ran: new coverage |
| `artifacts/<target>/` | no | the inputs that crashed, hung or ran out of memory |
| `target/` | no | the build |

## Each night

`.github/workflows/fuzz.yml` runs every target for 5 minutes a night, at 03:17 UTC. It can also be run by hand, with
a number of seconds per target. The corpus of each target is kept from one night to the next in the CI's cache. A
crash fails the job and its input is uploaded as the artifact `fuzz-crash-<target>`.

## When a target crashes

```sh
gh run download <run id> --repo IGNF/isard -n fuzz-crash-decode   # the input that crashed, from CI
cargo fuzz run decode artifacts/decode/crash-…                     # replays it, with the backtrace
cargo fuzz tmin decode artifacts/decode/crash-…                    # the smallest input that still crashes
```

Fix the parser: check the size or the offset before using it, give an error. Then add the minimized input to the
crate's tests, so the case stays covered without the fuzzer.

## A new parser

A parser of downloaded bytes gets its target:

1. Write `fuzz_targets/<name>.rs` with `fuzz_target!`, and a doc comment saying what it feeds.
2. Add a `[[bin]]` for it to `Cargo.toml`.
3. Put a few small valid inputs in `seeds/<name>/`.
4. Add `<name>` to the matrix of `fuzz.yml`.
5. List it in the table above.
