//! Gaussian splats on the GPU, as every backend with compute draws them: their vertices in a table, two `Rgba32Uint`
//! texels a splat (`STRIDE` bytes): x, y, z (f32) around the anchor, the RGBA, then the covariance's six values as half
//! floats (xx, xy | xz, yy | yz, zz), shares of its largest variance, then that variance (f32, square metres): half
//! floats alone would not hold a splat of 256 m or more, nor one under a tenth of a millimetre. Their order back to
//! front is a storage buffer, sorted again on the GPU when the view turned by more than a degree (a counting sort of
//! their depths in 65,536 bins; their depth being along the view's direction, moving without turning keeps their order:
//! `compute::Kernel::Splats*`, `sort.wgsl`), then they are projected once a frame in that order
//! (`Kernel::SplatsProject`, `splats.wgsl`) into the instances their quads are drawn from (`Material::Splats`).
//!
//! Two splats in one bin keep no order between them (the sort's places are taken atomically): a bin is a 65,536th of
//! the tile's depth.

use super::compute::{DispatchList, Kernel, workgroups_of};
use crate::formats::gltf::Splats;
use isard_rhi::memory::{Buffer, BufferUse, Gpu, Group, Handle, Table, TableFormat};

/// Bytes of a splat's vertex
pub const STRIDE: usize = 32;

/// The vertices of decoded splats (`STRIDE` bytes each)
#[must_use]
pub fn vertices(splats: &Splats) -> Vec<u8> {
    let mut out = Vec::with_capacity(splats.colors.len() * STRIDE);

    for ((position, color), covariance) in splats
        .positions
        .as_chunks::<3>()
        .0
        .iter()
        .zip(&splats.colors)
        .zip(&splats.covariances)
    {
        for coordinate in position {
            out.extend_from_slice(&coordinate.to_le_bytes());
        }

        out.extend_from_slice(color);

        let [xx, _, _, yy, _, zz] = *covariance;
        let largest = xx.max(yy).max(zz);

        for value in covariance {
            // Divided, not multiplied by an inverse, which is infinite for the smallest splats
            let share = if largest > 0.0 { value / largest } else { 0.0 };

            out.extend_from_slice(&half(share).to_le_bytes());
        }

        out.extend_from_slice(&largest.to_le_bytes());
    }

    out
}

/// The bits of a half float nearest `v` (rounded to nearest even, subnormals kept, infinite past 65504)
#[must_use]
pub fn half(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exponent = ((bits >> 23) & 0xff) as i32;
    let mantissa = bits & 0x7f_ffff;

    if exponent == 0xff {
        return sign | 0x7c00 | if mantissa == 0 { 0 } else { 0x200 };
    }

    let e = exponent - 127 + 15;

    if e >= 0x1f {
        return sign | 0x7c00;
    }
    if e <= 0 {
        if e < -10 {
            return sign;
        }

        // Subnormal: the implicit bit made explicit, shifted down
        let m = mantissa | 0x80_0000;
        let shift = (14 - e) as u32;
        let rounded = (m + (1 << (shift - 1)) - 1 + ((m >> shift) & 1)) >> shift;

        return sign | rounded as u16;
    }

    let rounded = mantissa + 0xfff + ((mantissa >> 13) & 1);

    if rounded & 0x80_0000 != 0 {
        return sign | (((e + 1) as u16) << 10);
    }

    sign | ((e as u16) << 10) | (rounded >> 13) as u16
}

/// Texels a row of a splats' table (two a splat), at least: wider for a tile of more splats than this many rows hold
/// (a single file's millions), the rows kept within the `MAX_SIDE` every GPU has
const SPLAT_ROW: u32 = 2048;
/// The side of a texture every GPU has: its rows, its width
const MAX_SIDE: u32 = 8192;
/// Bytes of a texel of a splats' table (`Rgba32Uint`)
const SPLAT_TEXEL: usize = 16;
/// Bytes of a projected splat (`splats.wgsl`'s `projected`, `Material::Splats`' instances)
pub const PROJECTED_STRIDE: usize = 32;
/// The sort's bins (`sort.wgsl`)
const BINS: u32 = 65_536;
/// The view's turn (the cosine between the directions) under which a tile's order is kept: about a degree
const KEEP: f32 = 0.999_85;

/// The texels a row of the table of `count` splats: `SPLAT_ROW`, doubled until its rows fit (`MAX_SIDE` wide at most,
/// 32 million splats)
#[must_use]
pub const fn splat_row(count: usize) -> u32 {
    let mut row = SPLAT_ROW;

    while (count * 2).div_ceil(row as usize) > MAX_SIDE as usize && row < MAX_SIDE {
        row *= 2;
    }

    row
}

/// The sort's uniforms (`sort.wgsl`'s `Sort`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SortUniforms {
    direction: [f32; 4],
    span: f32,
    count: u32,
    pad: [u32; 2],
}

/// The dot product of two vectors
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0].mul_add(b[0], a[1].mul_add(b[1], a[2] * b[2]))
}

/// Whether splats sorted for the view direction `sorted_for` (none: never sorted) want sorting again for `direction`
/// (both in the tile's frame, unit): the view turned by more than about a degree
#[must_use]
pub fn turned(sorted_for: Option<[f32; 3]>, direction: [f32; 3]) -> bool {
    sorted_for.is_none_or(|sorted| dot(sorted, direction) < KEEP)
}

/// A tile's splats (a piece a file): their data, their order, what their sort and projection work in
pub struct SplatPiece {
    /// Their data, two texels a splat, `splat_row` texels a row
    data: Table,
    /// Their order back to front: written by the sort, read by the projection
    order: Buffer,
    /// How many
    pub count: u32,
    /// The box of their centers (tile frame): the depths the sort spreads its bins between
    bounds: [[f32; 3]; 2],
    /// The view direction (in the tile's frame) the order was sorted for, none yet
    sorted_for: Option<[f32; 3]>,
    /// The sort's uniforms and each splat's bin, made the first time it is sorted
    sort: Option<(Buffer, Buffer)>,
    /// Their projection for the frame, made the first time they are drawn
    projected: Option<Buffer>,
    /// To sort before they are projected (the view turned): cleared once dispatched (`dispatch`)
    due: std::cell::Cell<bool>,
}

impl SplatPiece {
    /// Splats in `gpu`'s memory from their vertices (`STRIDE` bytes each), their order first as they come; None
    /// for none
    ///
    /// # Errors
    ///
    /// When the GPU cannot make their table
    pub fn new(gpu: &dyn Gpu, vertices: &[u8]) -> Result<Option<Self>, String> {
        let count = vertices.len() / STRIDE;

        if count == 0 {
            return Ok(None);
        }

        let row = splat_row(count);
        let rows = (count * 2).div_ceil(row as usize) as u32;
        let data = gpu.grid(TableFormat::Rgba32Uint, (row, rows))?;
        let mut texels = vertices[..count * STRIDE].to_vec();

        texels.resize(row as usize * rows as usize * SPLAT_TEXEL, 0);
        gpu.write_table(&data, &texels);

        let order: Vec<u32> = (0..count as u32).collect();
        let center = |v: &[u8; STRIDE]| -> [f32; 3] {
            std::array::from_fn(|i| f32::from_le_bytes([v[i * 4], v[i * 4 + 1], v[i * 4 + 2], v[i * 4 + 3]]))
        };
        let bounds = vertices[..count * STRIDE]
            .as_chunks::<STRIDE>()
            .0
            .iter()
            .map(center)
            .fold([[f32::INFINITY; 3], [f32::NEG_INFINITY; 3]], |[lo, hi], c| {
                [
                    std::array::from_fn(|i| lo[i].min(c[i])),
                    std::array::from_fn(|i| hi[i].max(c[i])),
                ]
            });

        Ok(Some(Self {
            data,
            order: gpu.buffer(BufferUse::Storage, bytemuck::cast_slice(&order)),
            count: count as u32,
            bounds,
            sorted_for: None,
            sort: None,
            projected: None,
            due: std::cell::Cell::new(false),
        }))
    }

    /// Its bytes in the GPU's memory: its table, its order, and from the start its sort and its projection, made when
    /// first drawn (a tile's bytes stay those counted at its loading)
    #[must_use]
    pub fn bytes(&self) -> usize {
        let count = self.count as usize;
        let row = splat_row(count) as usize;

        (count * 2).div_ceil(row) * row * SPLAT_TEXEL + count * (4 + 4 + PROJECTED_STRIDE)
    }

    /// Sorted again on the GPU when the view turned from its order (`due`), along `direction`; its projection made
    /// the first time
    pub fn prepare(&mut self, gpu: &dyn Gpu, direction: [f32; 3]) {
        if self.projected.is_none() {
            self.projected = Some(gpu.buffer(BufferUse::Storage, &vec![0; self.count as usize * PROJECTED_STRIDE]));
        }
        if !turned(self.sorted_for, direction) {
            return;
        }

        let (uniforms, _) = self.sort.get_or_insert_with(|| {
            (
                gpu.uniforms(size_of::<SortUniforms>() as u64),
                gpu.buffer(BufferUse::Storage, &vec![0; self.count as usize * 4]),
            )
        });
        // The depths of the box's corners along the view: the farthest and the nearest
        let [lo, hi] = self.bounds;
        let (near, far) = (0..8)
            .map(|k| {
                let corner = [0, 1, 2].map(|axis| if k >> axis & 1 == 0 { lo[axis] } else { hi[axis] });

                dot(corner, direction)
            })
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(n, f), d| (n.min(d), f.max(d)));

        gpu.write(
            uniforms,
            0,
            bytemuck::bytes_of(&SortUniforms {
                direction: [direction[0], direction[1], direction[2], far],
                span: (near - far).min(-1e-6),
                count: self.count,
                pad: [0; 2],
            }),
        );
        self.sorted_for = Some(direction);
        self.due.set(true);
    }

    /// Its dispatches of the frame added to `dispatches`, their groups those of `bindings`: its sort where the view
    /// turned since the last one (the bins cleared, counted, scanned, the splats placed), then its projection
    pub fn dispatch(&self, dispatches: &mut DispatchList, bindings: Handle) {
        let grid = workgroups_of(self.count);

        if self.due.replace(false) {
            dispatches.push(Kernel::SplatsClear, bindings, [BINS / 256, 1, 1]);
            dispatches.push(Kernel::SplatsCount, bindings, grid);
            dispatches.push(Kernel::SplatsScan, bindings, [1, 1, 1]);
            dispatches.push(Kernel::SplatsPlace, bindings, grid);
        }
        dispatches.push(Kernel::SplatsProject, bindings, grid);
    }

    /// The group `kernel` works in (group 2): the projection's, or the sort's with the `bins` it counts in
    /// (`sort_bins`); None before `prepare` made its buffers
    #[must_use]
    pub fn kernel_group(&self, kernel: Kernel, bins: Option<&Buffer>) -> Option<Group<'_>> {
        if kernel == Kernel::SplatsProject {
            return Some(Group::tables(&[
                None,
                None,
                None,
                None,
                None,
                None,
                Some(self.order.object()),
                Some(self.projected.as_ref()?.object()),
            ]));
        }

        let (uniforms, keys) = self.sort.as_ref()?;

        Some(Group::tables(&[
            None,
            None,
            Some(uniforms.object()),
            Some(bins?.object()),
            Some(keys.object()),
            Some(self.order.object()),
        ]))
    }

    /// The group of its data, read by its kernels and by its draws in the frame's pass
    #[must_use]
    pub fn data_group(&self) -> Group<'_> {
        Group::tables(&[Some(self.data.object())])
    }

    /// The instances its quads are drawn from: its projection for the frame, once `prepare` made it
    #[must_use]
    pub const fn instances(&self) -> Option<&Buffer> {
        self.projected.as_ref()
    }
}

/// The bins the sorts count in, one piece after the other (`SplatPiece::kernel_group`)
#[must_use]
pub fn sort_bins(gpu: &dyn Gpu) -> Buffer {
    gpu.buffer(BufferUse::Storage, &vec![0; BINS as usize * 4])
}

/// The view of a tile's splats from `to_clip` (the tile's frame to the clip space: the view's projection times the
/// tile's frame about its anchor): the depth of its anchor (the farthest tile drawn first) and the view's direction in
/// the tile's frame (unit), along which they are sorted. The clip `w` in perspective; through parallel rays it is 1
/// everywhere, and the clip `z` grows with the distance
#[must_use]
pub fn view_of(to_clip: &glam::DMat4) -> (f64, [f32; 3]) {
    let row = if to_clip.row(3).truncate() == glam::DVec3::ZERO {
        to_clip.row(2)
    } else {
        to_clip.row(3)
    };

    (row.w, row.truncate().normalize_or_zero().as_vec3().to_array())
}

/// The tiles with splats drawn this frame (`tiles`: their places in the frame's order and their frames to the clip
/// space, `view_of`), the farthest first (the order their splats are drawn in, blended over each other), each with the
/// view's direction in its frame
#[must_use]
pub fn splat_order(tiles: impl IntoIterator<Item = (usize, glam::DMat4)>) -> Vec<(usize, [f32; 3])> {
    let mut by_depth: Vec<(usize, f64, [f32; 3])> = tiles
        .into_iter()
        .map(|(k, to_clip)| {
            let (depth, direction) = view_of(&to_clip);

            (k, depth, direction)
        })
        .collect();

    by_depth.sort_by(|a, b| b.1.total_cmp(&a.1));
    by_depth.into_iter().map(|(k, _, direction)| (k, direction)).collect()
}

/// A tile's splats, a piece a file (`addSplats`), each with the box of its centers (`bounds`, the tile's frame): in the
/// order they draw along `direction`, the farthest first, by the depth of their box's farthest corner (a capture's
/// background, kilometres across, before the scene in front of it); pieces as far kept in their order
pub fn order_pieces<T>(pieces: &mut [T], direction: [f32; 3], bounds: impl Fn(&T) -> [[f32; 3]; 2]) {
    let far = |piece: &T| -> f32 {
        let [lo, hi] = bounds(piece);

        (0..3).map(|i| (lo[i] * direction[i]).max(hi[i] * direction[i])).sum()
    };

    // By insertion (a few pieces; no sort's code in the modules): those as far keep their order
    for i in 1..pieces.len() {
        let mut j = i;

        while j > 0 && far(&pieces[j - 1]) < far(&pieces[j]) {
            pieces.swap(j - 1, j);
            j -= 1;
        }
    }
}

/// A tile's splats prepared for the frame along `direction` (the view's in its frame, `splat_order`): in their order
/// (`order_pieces`), each sorted again on the GPU where the view turned from its order and its projection made the
/// first time (`SplatPiece::prepare`)
pub fn prepare_pieces(pieces: &mut [SplatPiece], gpu: &dyn Gpu, direction: [f32; 3]) {
    order_pieces(pieces, direction, |piece| piece.bounds);
    for piece in pieces.iter_mut() {
        piece.prepare(gpu, direction);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_floats_round_to_nearest() {
        assert_eq!(half(1.0), 0x3c00);
        assert_eq!(half(-2.0), 0xc000);
        assert_eq!(half(65504.0), 0x7bff);
        assert_eq!(half(1e6), 0x7c00);
        assert_eq!(half(5.960_464_5e-8), 0x0001);
        assert_eq!(half(1e-9), 0);
        assert_eq!(half(0.333_333_34), 0x3555);
    }

    #[test]
    fn a_splat_is_two_texels() {
        let splats = Splats {
            positions: vec![1.0, 2.0, 3.0],
            // 1000 m across x, more than a half float holds in square metres
            covariances: vec![[1e6, 0.0, 0.0, 5e5, 0.0, 1.0]],
            colors: vec![[10, 20, 30, 40]],
        };
        let v = vertices(&splats);

        assert_eq!(v.len(), STRIDE);
        assert_eq!(&v[12..16], &[10, 20, 30, 40]);
        assert_eq!(&v[16..18], &half(1.0).to_le_bytes());
        assert_eq!(&v[22..24], &half(0.5).to_le_bytes());
        assert_eq!(&v[28..], &1e6_f32.to_le_bytes());
    }

    #[test]
    fn a_large_tile_widens_its_rows_within_the_largest_texture() {
        assert_eq!(splat_row(1), SPLAT_ROW);
        assert_eq!(splat_row(SPLAT_ROW as usize / 2 * MAX_SIDE as usize), SPLAT_ROW);
        assert_eq!(splat_row(SPLAT_ROW as usize / 2 * MAX_SIDE as usize + 1), 2 * SPLAT_ROW);
        // 32 million splats at most: the rows never past the side
        assert_eq!(splat_row(usize::MAX / 4), MAX_SIDE);
    }

    #[test]
    fn the_order_is_kept_until_the_view_turns_by_a_degree() {
        let x = [1.0, 0.0, 0.0];
        let turn = |degrees: f32| [degrees.to_radians().cos(), degrees.to_radians().sin(), 0.0];

        assert!(turned(None, x));
        assert!(!turned(Some(x), turn(0.5)));
        assert!(turned(Some(x), turn(1.5)));
    }

    #[test]
    fn through_parallel_rays_the_farthest_tile_is_first_too() {
        use glam::{DMat4, DVec3, dcamera::rh};

        // Seen from 100 m up, looking down: tiles at the altitudes 10, 0 and 20
        let view = rh::proj::opengl::orthographic(-50.0, 50.0, -50.0, 50.0, 1.0, 200.0)
            * rh::view::look_to_mat4(DVec3::Z * 100.0, DVec3::NEG_Z, DVec3::Y);
        let order = splat_order(
            [10.0, 0.0, 20.0]
                .into_iter()
                .map(|z| view * DMat4::from_translation(DVec3::Z * z))
                .enumerate(),
        );

        assert_eq!(order.iter().map(|(k, _)| *k).collect::<Vec<_>>(), [1, 0, 2]);
        assert!(
            order
                .iter()
                .all(|(_, [x, y, z])| x.abs() < 1e-6 && y.abs() < 1e-6 && (z + 1.0).abs() < 1e-6)
        );
    }

    #[test]
    fn the_farthest_piece_first_and_pieces_as_far_in_their_order() {
        // Boxes along x, the view looking along +x: the farther, the larger their x
        let pieces = |xs: &[f32]| -> Vec<(usize, [[f32; 3]; 2])> {
            xs.iter()
                .enumerate()
                .map(|(k, &x)| (k, [[x, 0.0, 0.0], [x + 1.0, 1.0, 1.0]]))
                .collect()
        };
        let mut drawn = pieces(&[0.0, 5.0, 2.0, 5.0]);

        order_pieces(&mut drawn, [1.0, 0.0, 0.0], |(_, bounds)| *bounds);
        assert_eq!(drawn.iter().map(|(k, _)| *k).collect::<Vec<_>>(), [1, 3, 2, 0]);
    }
}
