//! The application's map opened from its options: the network and the image decoder, the relief and the basemap, then
//! the layers asked for in the command line, the later over the earlier

use super::Options;
use super::backend::NativeBackend;
use super::map::{Basemap, SOURCE_TILES, TERRAIN};
use super::native_map::{NativeMap, light};
use super::network::{self, Shared, Wake};
use super::opening::Opening;
use super::placed::{PlacedThings, Things};
use super::vectors::{BASEMAP, BUILDINGS, LABELS, SharedStyle, VectorLayer};
use super::{file_path, file_url, imagery, military, tactical};
use isard_graphic_engine::renderer::ground::Look;
use isard_layers::backdrop;
use isard_layers::city::models::Instance;
use isard_layers::city::models::file::ModelFormat;
use isard_layers::city::native::decode_images;
use isard_layers::city::tiles3d::layer::{Tiles3dHost, Tiles3dLayer, Tiles3dOptions};
use isard_layers::fields::layer::{FlowLayer, PARTICLES, TRAIL};
use isard_layers::fields::street_wind::StreetWindLayer;
use isard_layers::layered_map::host::LayersHost;
use isard_layers::lidar::layer::{PointCloudCrs, PointCloudLayer, own_or_built_in};
use isard_layers::maplibre_style::known_styles::basemap_style;
use isard_layers::xyz::grid::Grid;
use isard_layers::xyz::layer::{RasterOptions, UNCLIPPED};
use isard_layers::xyz::native::{Native, set_network};
use isard_map::camera::MAX_PITCH;
use isard_map::map::failures::LayerFailures;
use isard_system::native::images::{Images, set_images};
use isard_system::native::threads::Threads;
use isard_system::native::{Network, Thread, block_on, cache_folder};
use std::cell::Cell;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::rc::Rc;
use std::sync::Arc;

/// The screen-space error (CSS pixels) above which a 3D tile is refined, as the page's default
const TILES3D_ERROR: f64 = 16.0;

/// Opens the map of `options` on `map`; `wake` is what the threads call once something is in. The layers whose files
/// are still read are returned, to add once they are in
///
/// # Errors
///
/// When a layer asked for cannot be made
pub(super) fn open<B: NativeBackend>(
    map: &mut NativeMap<B>,
    options: &Options,
    wake: &Wake,
) -> Result<Opening<B>, String> {
    let http = open_network(options.cache, wake)?;

    look(map, options);
    add_relief(map)?;
    add_basemap(map, options.basemap);

    let shared = Arc::new(Shared::new(http.clone(), SOURCE_TILES));

    add_vectors(map, (&shared, &SharedStyle::default()), &options.placed, wake)?;

    add_tiles3d(map, &options.tiles3d, &http, wake)?;

    // Those after a layer whose file is read wait for it: they are drawn over it
    let mut opening = Opening::new(wake.clone());
    let files = DiskOrNetwork(http.clone());

    for url in &options.nitf {
        add_nitf(&mut opening, &files, url);
    }

    let (urls, http_of, wake_of) = (options.point_clouds.clone(), http.clone(), wake.clone());

    opening.then(move |map| add_point_clouds(map, &urls, &http_of, &wake_of));
    if let Some(path) = options.wind.clone() {
        let files = files.clone();

        opening.read(move || {
            let fields = wind_fields(&files, &path)?;

            Ok(Box::new(|map| add_wind(map, fields)))
        });
    }
    if let Some(wind) = options.street_wind {
        let (http, wake) = (http.clone(), wake.clone());

        opening.then(move |map| add_street_wind(map, wind, &http, &wake));
    }

    let (urls, center, wake) = (options.models.clone(), options.view.center, wake.clone());

    opening.then(move |map| add_models(map, &urls, center, (&http, &wake)));
    add_images(&mut opening, options, &files);
    // The tactical graphics under the units, as on the page
    for json in &options.tactical {
        let (json, files) = (json.clone(), files.clone());

        opening.read(move || {
            let graphics = tactical::read(&json, &files, tactical::glyphs_from(&files.0))?;

            Ok(Box::new(|map| graphics.add(map)))
        });
    }
    for json in &options.military {
        let (json, files) = (json.clone(), files.clone());

        opening.read(move || {
            let symbols = military::read(&json, &files)?;

            Ok(Box::new(|map| symbols.add(map).map(|_| ())))
        });
    }

    Ok(opening)
}

/// The basemap's buildings and labels, and the things placed on it, drawn from `style` once it is loaded (the
/// application's default basemap: a thread loads it from the network), its tiles and sprites fetched through `shared`;
/// `wake` is called once the style or a tile is in
///
/// # Errors
///
/// When a layer cannot be made
pub fn add_vectors(
    map: &mut NativeMap<impl NativeBackend>,
    (shared, style): (&Arc<Shared>, &SharedStyle),
    placed: &[Things],
    wake: &Wake,
) -> Result<(), String> {
    map.buildings = Some(VectorLayer::new(map, BUILDINGS, (shared, style), wake)?);
    map.labels = Some(VectorLayer::new(map, LABELS, (shared, style), wake)?);
    map.placed = Some(PlacedThings::new(placed, shared, style, wake));

    Ok(())
}

/// The camera where the options put it over the Earth, the sky, the light of the day or the night
fn look(map: &mut NativeMap<impl NativeBackend>, options: &Options) {
    let view = &options.view;
    let camera = &mut map.map_view.layered.map.nav.camera;

    camera.body = isard_geodesy::body::Body::EARTH;
    camera.globe = true;
    camera.set_zoom_range(0.0, 22.0);
    camera.set_max_pitch(MAX_PITCH);
    camera.set_view(view.center[0], view.center[1], view.zoom, view.pitch, view.bearing);

    let sky = &mut map.map_view.backdrop;

    sky.enabled = true;
    sky.halo = backdrop::HALO;
    sky.color = options.basemap.sea();
    map.set_sun(light(options.night, view.center));
}

/// The IGN's relief under everything
fn add_relief(map: &mut NativeMap<impl NativeBackend>) -> Result<(), String> {
    isard_layers::relief::layer::set_terrain(
        &mut map.map_view.layered.map,
        map.backend.memory(),
        Some(TERRAIN),
        Vec::new(),
        Vec::new(),
        map.map_view.redraw.clone(),
    )
    .map(|_credits| ())
}

/// The Géoplateforme's basemap from its WMTS
fn add_basemap(map: &mut NativeMap<impl NativeBackend>, basemap: Basemap) {
    let (url, grid) = basemap.source();
    let zooms = basemap.zooms(grid.as_deref());

    map.add_raster(raster(url, zooms, grid), look_of(basemap.preset().saturation));
}

/// A raster layer on the ground from tiles of 256 pixels at `url`, in `grid` where it is not Web Mercator's
fn raster(url: String, (min_z, max_z): (u8, u8), grid: Option<Rc<Grid<Native>>>) -> RasterOptions<Native> {
    RasterOptions {
        url,
        min_z,
        max_z,
        ground: true,
        relief: None,
        body: isard_geodesy::body::Body::default(),
        size: 256,
        loader: None,
        grid,
        cog: None,
        blank: Rc::from([]),
    }
}

/// An opaque raster of this saturation, shown whole
const fn look_of(saturation: f32) -> Look {
    Look {
        opacity: 1.0,
        saturation,
        clip: UNCLIPPED,
    }
}

/// The 3D Tiles layers asked for, their contents loaded on threads as the page's decoding workers load them
fn add_tiles3d(
    map: &mut NativeMap<impl NativeBackend>,
    urls: &[String],
    http: &Network,
    wake: &Wake,
) -> Result<(), String> {
    if urls.is_empty() {
        return Ok(());
    }

    let tasks = map.map_view.layered.tiles3d_tasks.clone();

    tasks
        .borrow_mut()
        .set_host(Box::new(tiles3d_threads(http.clone(), wake)?));
    for url in urls {
        let options = Tiles3dOptions {
            url: url.clone(),
            max_error: TILES3D_ERROR,
            geoid: false,
            compress_textures: true,
            splats: None,
        };
        let host = Tiles3dHost {
            tasks: tasks.clone(),
            decode_images: Some(Rc::new(decode_images)),
            host: Rc::new(LayersHost::<Native>::new(map.map_view.redraw.clone())),
        };

        map.add_layer(Tiles3dLayer::new(options, host));
    }

    Ok(())
}

/// A file's bytes already read, handed over the first time they are asked for
struct Held(Cell<Option<Vec<u8>>>);

impl isard_system::Fetch for Held {
    type Body = Vec<u8>;

    fn fetch(
        &self,
        _: &isard_system::Request,
    ) -> impl Future<Output = Result<Option<Vec<u8>>, isard_system::FetchError>> {
        std::future::ready(Ok(self.0.take()))
    }
}

/// A NITF file's images (`--nitf`), added by `add_nitf_images` once the file is read whole
fn add_nitf<B: NativeBackend>(opening: &mut Opening<B>, files: &DiskOrNetwork, url: &str) {
    let (files, url) = (files.clone(), url.to_owned());

    opening.read(move || {
        let bytes = files.read(&url).map_err(|error| format!("--nitf {error}"))?;

        Ok(Box::new(move |map| add_nitf_images(map, &url, bytes)))
    });
}

/// The images of the NITF file at `url` over the map, each a raster layer whose grid is placed by the image's corners
/// (`isard_layers::xyz::nitf`), as the SDK's `addNitf` adds them. The file's `bytes` are parsed on the window's thread:
/// `nitf` keeps the files open on the thread that makes their tiles
fn add_nitf_images(map: &mut NativeMap<impl NativeBackend>, url: &str, bytes: Vec<u8>) -> Result<(), String> {
    let held = Held(Cell::new(Some(bytes)));
    let found = block_on(isard_layers::xyz::nitf::layers(&held, url, None))
        .map_err(|error| format!("--nitf {url}: {error}"))?;

    if let Some(unread) = found.unread {
        eprintln!("--nitf {url}: {unread}");
    }

    for layer in found.layers {
        let corners = isard_layers::xyz::nitf::Corners::from(layer.corners);
        let grid = Grid::new(
            layer.grid.matrices.iter().map(Into::into).collect(),
            layer.grid.bounds,
            Box::new(corners),
        );

        // Its zooms those of its grid, its colors as they are
        map.add_raster(raster(layer.url, grid.zooms(), Some(Rc::new(grid))), look_of(1.0));
    }

    Ok(())
}

/// The point clouds asked for, their contents loaded on threads as the page's decoding workers load them
fn add_point_clouds(
    map: &mut NativeMap<impl NativeBackend>,
    urls: &[String],
    http: &Network,
    wake: &Wake,
) -> Result<(), String> {
    if urls.is_empty() {
        return Ok(());
    }

    let tasks = map.map_view.layered.point_cloud_tasks.clone();

    tasks
        .borrow_mut()
        .set_host(Box::new(point_cloud_threads(http.clone(), wake)?));
    for url in urls {
        let crs = (own_or_built_in(None), PointCloudCrs::default());
        let host = Rc::new(LayersHost::<Native>::new(map.map_view.redraw.clone()));
        let layer = PointCloudLayer::new(map.gpu(), Some(url.clone()), crs, tasks.clone(), host)?;

        map.map_view.layered.map.layers.add(Box::from(layer));
    }

    Ok(())
}

/// The wind of a model's file (`--wind`), its particles moving
fn add_wind(
    map: &mut NativeMap<impl NativeBackend>,
    fields: Vec<isard_layers::fields::wind::TimedField>,
) -> Result<(), String> {
    let mut layer = FlowLayer::new(map.gpu(), PARTICLES, TRAIL)?;

    layer.set_fields(fields);
    layer.set_playing(true);
    map.add_layer(layer);

    Ok(())
}

/// The wind through the streets around the view (`--street-wind`), its squares solved on threads as the page's decoding
/// workers solve them
fn add_street_wind(
    map: &mut NativeMap<impl NativeBackend>,
    [u, v]: [f64; 2],
    http: &Network,
    wake: &Wake,
) -> Result<(), String> {
    let threads = street_wind_threads(http.clone(), wake)?;
    let failures = LayerFailures::new(map.map_view.failures.clone(), map.map_view.layered.map.layers.next_id());
    let mut layer = StreetWindLayer::new(FlowLayer::new(map.gpu(), PARTICLES, TRAIL)?, failures);
    let tasks = &mut map.map_view.layered.street_wind_tasks;

    tasks.set_host(Box::new(threads));
    layer.set_streets(street_wind_streets(), tasks);
    layer.set_wind(u, v);
    layer.flow.set_style(&street_wind_style())?;
    layer.flow.set_playing(true);
    map.add_layer(layer);

    Ok(())
}

/// The model layers asked for (`--model`), their files loaded on threads as the page's decoding workers load them, each
/// model standing at the view's center on the relief; a `.dae` read as COLLADA
fn add_models(
    map: &mut NativeMap<impl NativeBackend>,
    urls: &[String],
    [lon, lat]: [f64; 2],
    (http, wake): (&Network, &Wake),
) -> Result<(), String> {
    if urls.is_empty() {
        return Ok(());
    }

    let threads = model_threads(http.clone(), wake)?;

    map.map_view.layered.model_files.set_host(Box::new(threads));
    for url in urls {
        let format = if is_collada(url) {
            ModelFormat::Collada
        } else {
            ModelFormat::Glb
        };

        map.add_model_file(
            url,
            format,
            (
                Instance::parse(&[lon, lat, 0.0, 0.0, 0.0, 0.0, 1.0]),
                isard_map::ground::AltitudeReference::Ground,
            ),
        );
    }

    Ok(())
}

/// Whether the file at `url` is a COLLADA document: its path's extension, the query (a token) and the fragment left out
fn is_collada(url: &str) -> bool {
    let path = url.split(['?', '#']).next().unwrap_or(url);

    path.to_ascii_lowercase().ends_with(".dae")
}

/// The images in the scene asked for, their photos read and decoded on threads
fn add_images<B: NativeBackend>(opening: &mut Opening<B>, options: &Options, files: &DiskOrNetwork) {
    for json in &options.projected_images {
        let (json, files) = (json.clone(), files.clone());

        opening.read(move || {
            let (projected, photo) = imagery::projected_image(&json, &files)?;

            Ok(Box::new(move |map| map.add_projected_image(&projected, &photo)))
        });
    }
    if let Some(json) = options.panoramas.clone() {
        let files = files.clone();

        opening.read(move || {
            let panorama = imagery::panorama(&json, &files)?;

            Ok(Box::new(|map| {
                map.panorama = Some(panorama);
                Ok(())
            }))
        });
    }

    let still = options.screenshot.is_some();

    for json in &options.videos {
        let (json, files) = (json.clone(), files.clone());

        opening.read(move || {
            let video = imagery::video(&json, &files)?;

            Ok(Box::new(move |map| map.add_video(video.open(still)?)))
        });
    }
}

/// The application's network (its answers kept with `cache`) given to the layers' host, and its image decoder's threads
fn open_network(cache: bool, wake: &Wake) -> Result<Network, String> {
    let http = if cache {
        Network::new(network::USER_AGENT, cache_folder("isard-native"))
    } else {
        Network::with_cache(network::USER_AGENT, None)
    };

    set_network(Some(Rc::new(network::Requests::new(&http, wake))));
    set_images(Images::new(available_threads() / 2, wake).map_err(|e| e.to_string())?);

    Ok(http)
}

/// The threads the machine runs at once
fn available_threads() -> usize {
    std::thread::available_parallelism().map_or(4, std::num::NonZero::get)
}

/// The threads loading the model layers' files (`isard_layers::city::models::file`) through `http`, or from the disk
/// for a `--model` path
fn model_threads(http: Network, wake: &Wake) -> Result<Threads<()>, String> {
    let files = DiskOrNetwork(http);

    Threads::new(
        2,
        "isard models",
        |_| Ok(()),
        move |input, ()| block_on(isard_layers::city::models::file::download_and_decode(&files, input)),
        wake,
    )
    .map_err(|e| e.to_string())
}

/// The threads loading the 3D Tiles layers' contents (`isard_layers::city::tiles3d::task`) through `http`, or from the
/// disk for a `file://` URL: a quarter of the machine's threads, at least two
fn tiles3d_threads(http: Network, wake: &Wake) -> Result<Threads<()>, String> {
    let files = DiskOrNetwork(http);

    Threads::new(
        (available_threads() / 4).max(2),
        "isard 3d tiles",
        |_| Ok(()),
        move |input, ()| block_on(isard_layers::city::tiles3d::task::download_and_decode(&files, input)),
        wake,
    )
    .map_err(|e| e.to_string())
}

/// The threads loading the point clouds' contents (`isard_layers::lidar::task`: heads, hierarchy pages, nodes decoded
/// into vertices) through `http`, or from the disk for a `file://` URL: a quarter of the machine's threads, at least two
fn point_cloud_threads(http: Network, wake: &Wake) -> Result<Threads<()>, String> {
    let files = DiskOrNetwork(http);

    Threads::new(
        (available_threads() / 4).max(2),
        "isard point clouds",
        |_| Ok(()),
        move |input, ()| block_on(isard_layers::lidar::task::download_and_decode(&files, input)),
        wake,
    )
    .map_err(|e| e.to_string())
}

/// The threads solving the street wind layers' squares (`isard_layers::fields::street_wind`), their tiles downloaded
/// through `http`
fn street_wind_threads(http: Network, wake: &Wake) -> Result<Threads<()>, String> {
    Threads::new(
        2,
        "isard street wind",
        |_| Ok(()),
        move |input, ()| {
            block_on(isard_layers::fields::street_wind::download_and_solve(
                &http, &Thread, input,
            ))
        },
        wake,
    )
    .map_err(|e| e.to_string())
}

/// The streets of `--street-wind`: the buildings of OpenFreeMap's Liberty style, as the web's example reads them
fn street_wind_streets() -> isard_layers::fields::street_wind::Streets {
    isard_layers::fields::street_wind::Streets {
        style: basemap_style(BASEMAP).expect("the basemap's style is known"),
        ..Default::default()
    }
}

/// The look of `--street-wind`'s trails, the web example's (`examples/wind-streets`): colored from calm to a gale at
/// street level, wide, many and fast enough to read the streets' flow at a glance, 3 m over the ground. The flow
/// layers' default (speeds up to 40 m/s, thin, slow) leaves a city's few m/s as short dark dots
fn street_wind_style() -> isard_layers::fields::layer::FlowStyle {
    let colors = [
        (0.0, "#1d4e89"),
        (2.0, "#2a9d8f"),
        (4.0, "#e9c46a"),
        (7.0, "#e76f51"),
        (10.0, "#9b2226"),
    ];

    isard_layers::fields::layer::FlowStyle {
        colors: colors.iter().map(|&(speed, color)| (speed, color.to_owned())).collect(),
        width: 2.5,
        height: 3.0,
        speed: 120.0,
        density: 90.0,
        ..Default::default()
    }
}

/// The wind of a model's file (`--wind`): read into grids, its east and north components paired by time
///
/// # Errors
///
/// The file cannot be read, is neither GRIB2 nor classic NetCDF, or holds no wind
fn wind_fields(files: &DiskOrNetwork, path: &str) -> Result<Vec<isard_layers::fields::wind::TimedField>, String> {
    let bytes = files.read(path).map_err(|e| format!("--wind {e}"))?;
    let grids = isard_layers::fields::read(&bytes).map_err(|e| format!("--wind {path}: {e}"))?;

    let fields =
        isard_layers::fields::wind::wind_fields(&grids, &isard_layers::fields::wind::WindComponents::default())?;

    if fields.is_empty() {
        return Err(format!(
            "--wind {path}: no wind in it (an east and a north component at the same time)"
        ));
    }

    Ok(fields)
}

/// The bytes of the file at `path`, those of `range` alone when one is asked for (a point cloud's node in its file),
/// cut at the file's end as an HTTP server cuts them
fn read_file(path: &str, range: Option<&std::ops::Range<u64>>) -> std::io::Result<Vec<u8>> {
    let Some(range) = range else {
        return std::fs::read(path);
    };
    let mut file = std::fs::File::open(path)?;
    let mut bytes = Vec::new();

    file.seek(SeekFrom::Start(range.start))?;
    file.take(range.end.saturating_sub(range.start))
        .read_to_end(&mut bytes)?;

    Ok(bytes)
}

/// The `Fetch` of the files that can be on the disk (models, 3D Tiles, point clouds, photos, plans). The application
/// reads the `file://` URLs, since the crates open no files; the network answers the others
#[derive(Clone)]
pub(super) struct DiskOrNetwork(pub(super) Network);

impl DiskOrNetwork {
    /// The whole file at `at`, a URL or a path
    ///
    /// # Errors
    ///
    /// When it is not found or not read, `at` said
    pub(super) fn read(&self, at: &str) -> Result<Vec<u8>, String> {
        let request = isard_system::Request::new(file_url(at)?);

        block_on(isard_system::Fetch::fetch(self, &request))
            .map_err(|e| format!("{at}: {e}"))?
            .ok_or_else(|| format!("{at}: not found"))
    }

    /// The text at `at`, a URL or a path
    ///
    /// # Errors
    ///
    /// As `read`, or when it is not UTF-8
    pub(super) fn read_text(&self, at: &str) -> Result<String, String> {
        String::from_utf8(self.read(at)?).map_err(|e| format!("{at}: {e}"))
    }
}

impl isard_system::Fetch for DiskOrNetwork {
    type Body = Vec<u8>;

    fn fetch(
        &self,
        request: &isard_system::Request,
    ) -> impl Future<Output = Result<Option<Vec<u8>>, isard_system::FetchError>> {
        let answer = match file_path(&request.url) {
            Some(path) => match read_file(&path, request.range.as_ref()) {
                Ok(bytes) => Ok(Some(bytes)),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(error) => Err(isard_system::FetchError::Network(format!("{path}: {error}"))),
            },
            None => self.0.get_blocking(request),
        };

        std::future::ready(answer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_system::{Fetch as _, Request};

    #[test]
    fn a_range_of_a_file_is_its_bytes_alone() {
        let path = std::env::temp_dir().join(format!("isard-range-{}", std::process::id()));
        let files = DiskOrNetwork(Network::new(network::USER_AGENT, None));
        let read = |range| {
            let request = Request {
                range,
                ..Request::new(format!("file://{}", path.display()))
            };

            block_on(files.fetch(&request)).expect("read").expect("a file")
        };

        std::fs::write(&path, b"0123456789").expect("a file written");

        let (whole, part, end) = (read(None), read(Some(2..5)), read(Some(8..20)));

        std::fs::remove_file(&path).expect("the file removed");
        assert_eq!(whole, b"0123456789");
        assert_eq!(part, b"234");
        assert_eq!(end, b"89");
    }

    #[test]
    fn a_file_without_wind_is_an_error() {
        let files = DiskOrNetwork(Network::new(network::USER_AGENT, None));

        assert!(wind_fields(&files, "/nowhere.grib2").is_err_and(|e| e.starts_with("--wind /nowhere.grib2")));
    }

    #[test]
    fn a_collada_file_behind_a_token() {
        assert!(is_collada("https://a.fr/house.DAE?token=x.glb"));
        assert!(!is_collada("https://a.fr/house.glb?from=house.dae"));
    }
}
