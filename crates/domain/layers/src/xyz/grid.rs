//! A raster's source in another grid than Web Mercator (a tile matrix set in Lambert-93, a COG, a NITF image): its
//! levels and its CRS (`Grid`), each Web Mercator tile planned as it is asked for (`super::reprojection`), the source
//! images its tiles were drawn from kept for the next ones (`super::source_images`). Known as the raster is added,
//! or read from the raster's file with its first tile (`GridSource`, `super::file_grid`).

use super::file_grid::FileGrid;
use super::host::{FetchFailure, Mosaic, RasterHost, TileRequest};
use super::kept::Kept;
use super::raster_download;
use super::reprojection::{Matrix, Plan, Reprojection, SourceCrs};
use super::source_images::{SOURCE_IMAGES, SourceImages, SourceTiles};
use isard_map::camera::tiles::TileId;
use std::cell::RefCell;
use std::rc::Rc;

/// A source in another grid than Web Mercator (`super::reprojection`): its grid and its CRS, each Web
/// Mercator tile planned as it is asked for
pub struct Grid<H: RasterHost> {
    /// Its levels and bounds, ready to plan tiles
    pub reprojection: Reprojection,
    /// Its CRS, converting the points of each plan
    crs: RefCell<Box<dyn SourceCrs>>,
    /// The source images its tiles were drawn from lately, for the next ones
    pub sources: SourceImages<H>,
    /// The values of a COG's source tiles a relief's tiles were sampled from lately
    pub(super) values: SourceTiles<super::cog::TileValues>,
}

/// A raster's grid: known as the raster is added, or its file's, read with its first tile (a COG's)
pub enum GridSource<H: RasterHost> {
    /// A grid given whole
    Known(Rc<Grid<H>>),
    /// The grid of the raster's file
    File(Rc<FileGrid<H>>),
}

impl<H: RasterHost> Grid<H> {
    /// The grid of `matrices` over `bounds` (longitudes and latitudes) in `crs`
    #[must_use]
    pub fn new(matrices: Vec<Matrix>, bounds: Option<[f64; 4]>, mut crs: Box<dyn SourceCrs>) -> Self {
        Self::planned_by(Reprojection::new(matrices, bounds, crs.as_mut()), crs)
    }

    /// The grid whose tiles `reprojection` plans, in `crs`
    fn planned_by(reprojection: Reprojection, crs: Box<dyn SourceCrs>) -> Self {
        Self {
            reprojection,
            crs: RefCell::new(crs),
            sources: SourceImages::default(),
            values: Kept::new(SOURCE_IMAGES),
        }
    }

    /// The grid of a file (a COG, a `GeoPackage`'s elevations): its levels as `matrices` over the box of its image in
    /// `crs` (`extent`: minimum x, minimum y, maximum x, maximum y), one sample colored by `colors`
    #[must_use]
    pub fn of_file(
        matrices: Vec<Matrix>,
        extent: [f64; 4],
        mut crs: Box<dyn SourceCrs>,
        colors: Option<super::cog::Colors>,
    ) -> Self {
        let bounds = super::cog::lon_lat_bounds(extent, crs.as_mut());
        let reprojection = Reprojection::of_image(matrices, bounds, crs.as_mut());
        let mut grid = Self::planned_by(reprojection, crs);

        grid.sources.colors = colors.map(Rc::new);
        grid
    }

    /// The map zooms its levels span (`Reprojection::zooms`)
    pub fn zooms(&self) -> (u8, u8) {
        self.reprojection.zooms(self.crs.borrow_mut().as_mut())
    }

    /// Whether the source reaches past Web Mercator's tiles towards a pole: its polar caps are drawn
    #[must_use]
    pub fn reaches_caps(&self) -> bool {
        self.reprojection.reaches_cap(true) || self.reprojection.reaches_cap(false)
    }

    /// The mosaic of a polar cap's image (the north or the south pole, `size` pixels a side) from the source
    /// whose template is `request`'s URL, its server's `blank` tiles left out, drawn by the GPU as a tile of the grid is
    /// (`Reprojection::plan_cap`)
    ///
    /// # Errors
    ///
    /// `FetchFailure::Missing` where the source has nothing there, else as a tile's sources fail
    pub async fn cap(
        &self,
        north: bool,
        size: u32,
        blank: &Rc<[(u32, u64)]>,
        request: &TileRequest<'_, H>,
    ) -> Result<Mosaic<H::Image>, FetchFailure> {
        let plan = self
            .reprojection
            .plan_cap(request.url, north, f64::from(size), self.crs.borrow_mut().as_mut())
            .ok_or(FetchFailure::Missing)?;

        raster_download::mosaic(&plan, &self.sources, blank, request).await
    }

    /// The plan of Web Mercator tile `tile` of `size` pixels from the source at `template`; none where it has nothing
    #[must_use]
    pub fn plan(&self, template: &str, tile: TileId, size: u32) -> Option<Plan> {
        self.reprojection.plan_tile(
            template,
            (tile.z, tile.x, tile.y),
            f64::from(size),
            self.crs.borrow_mut().as_mut(),
        )
    }
}
