//! The masks of the raster layers (`isard_core::raster::mask`) applied in their pools, without a GPU: a tile the mask
//! leaves out is cleared in its slot, a tile it cuts has its texels left out cleared (their alpha 0, their colors kept
//! for the filtering at the cut) once its image is copied in. For each polygon crossing it, its rings' triangles invert
//! the stencil's low bit of the slot (even-odd: its holes), then its box marks the high bit where the low one is set,
//! and clears the low one: the polygons joined in the high bit. A triangle over the slot then clears where the high
//! bit leaves out (`Material::RasterMask`). Done once a tile, before the frame's passes read the pool: a list a slot
//! (`MaskJobs::stages`), each into its slot (`Masking`).

use isard_graphic_engine::renderer::draw::{Bindings, Draw, DrawList, Material, Mesh, Pass, Passes, Resources, Span};
use isard_graphic_engine::renderer::graph::Target;
use isard_graphic_engine::renderer::material::MaskPart;
use isard_rhi::memory::Handle;
use isard_rhi::memory::{Buffer, BufferUse, Gpu, Image, TargetFormat};
use isard_rhi::pipeline::MASK_KEPT;

/// What a slot of a pool is made, once its image is copied in
pub enum Job {
    /// Cleared, without an image: wholly left out
    Clear(u16),
    /// Its texels cleared outside the polygons (inside with `outside`): their vertices and counts, as `Cover::Cut`
    /// gives them (each polygon's rings' triangles, then its box's two)
    Cut {
        /// Its slot
        slot: u16,
        /// The polygons' rings and boxes, clip space over the slot
        vertices: Vec<[f32; 2]>,
        /// The vertices of each polygon's rings (its box's six after)
        counts: Vec<u32>,
        /// The texels inside the polygons cleared, else outside
        outside: bool,
    },
}

/// A slot's list: its polygons counted and joined, the slot cleared where the mask says; wholly cleared (no draw)
struct Stage {
    list: DrawList,
    slot: u16,
    clear: bool,
}

/// A layer's masking of the frame: the jobs queued since the last, made into lists a slot, their points and the
/// stencil of a slot's side in the GPU's memory
#[derive(Default)]
pub struct MaskJobs {
    queued: Vec<Job>,
    stages: Vec<Stage>,
    /// The frame's points and their indices (in order: the rings drawn as indexed triangles)
    mesh: Option<(Buffer, Buffer)>,
    stencil: Option<(u32, Image)>,
}

impl MaskJobs {
    /// Queues a slot's job, for the next frame
    pub fn push(&mut self, job: Job) {
        self.queued.push(job);
    }

    /// The jobs queued made into this frame's lists (the last frame's let go), their points uploaded, the stencil
    /// made for a pool of slots of `side` texels
    pub fn prepare(&mut self, gpu: &dyn Gpu, side: u32) {
        self.stages.clear();
        if self.queued.is_empty() {
            return;
        }
        if self.stencil.as_ref().is_none_or(|(at, _)| *at != side) {
            self.stencil = gpu
                .target(TargetFormat::Depth, (side, side))
                .ok()
                .map(|image| (side, image));
        }

        let jobs = std::mem::take(&mut self.queued);
        let points: Vec<[f32; 2]> = jobs
            .iter()
            .flat_map(|job| match job {
                Job::Cut { vertices, .. } => vertices.as_slice(),
                Job::Clear(_) => &[],
            })
            .copied()
            .collect();
        let indices: Vec<u32> = (0..points.len() as u32).collect();

        self.mesh = (!points.is_empty()).then(|| {
            (
                gpu.buffer(BufferUse::Vertices, bytemuck::cast_slice(&points)),
                gpu.buffer(BufferUse::Indices, bytemuck::cast_slice(&indices)),
            )
        });

        let off_frame = Passes::NONE.with(Pass::Offscreen);
        let handles = (Handle(0), Handle(0));
        let part = |part| Material::RasterMask { part };
        let mut first = 0u32;

        for job in jobs {
            let mut list = DrawList::default();

            list.clear(off_frame);
            match job {
                Job::Clear(slot) => self.stages.push(Stage {
                    list,
                    slot,
                    clear: true,
                }),
                Job::Cut {
                    slot, counts, outside, ..
                } => {
                    // Each polygon counted, then joined into the high bit over its box
                    for count in counts {
                        list.set_reference(0);
                        list.push(part(MaskPart::Rings), handles, &[(first, first + count)]);
                        first += count;
                        list.set_reference(MASK_KEPT);
                        list.push(part(MaskPart::Box), handles, &[(first, first + 6)]);
                        first += 6;
                    }
                    // Within the polygons: cleared where none kept it; outside them: where one did
                    list.set_reference(if outside { MASK_KEPT } else { 0 });
                    list.push_spans(part(MaskPart::Cover), handles, [Span::instances((0, 1), (0, 3))]);
                    self.stages.push(Stage {
                        list,
                        slot,
                        clear: false,
                    });
                }
            }
        }
    }

    /// Forgets the jobs queued and the frame's lists: the pool read again from nothing
    pub fn clear(&mut self) {
        self.queued.clear();
        self.stages.clear();
    }

    /// This frame's lists, a slot each
    pub fn stages(&self) -> impl Iterator<Item = &DrawList> {
        self.stages.iter().map(|stage| &stage.list)
    }
}

/// A layer's masking as the backend draws it into its pool (`pool`): what its lists' handles name, the slot of each
pub struct Masking<'a> {
    /// The layer's jobs
    pub jobs: &'a MaskJobs,
    /// Its pool's image, its slots its layers
    pub pool: &'a Image,
}

impl Resources for Masking<'_> {
    fn mesh(&self, draw: &Draw) -> Option<Mesh<'_>> {
        // The slot's cover: no buffers
        let points = draw.material != Material::RasterMask { part: MaskPart::Cover };
        let (vertices, indices) = match &self.jobs.mesh {
            Some((vertices, indices)) if points => (Some(vertices), Some(indices)),
            _ => (None, None),
        };

        Some(Mesh {
            vertices,
            indices,
            instances: None,
            more: None,
            short: false,
        })
    }

    fn bindings(&self, _: &Draw) -> Option<Bindings<'_>> {
        Some(Bindings::None)
    }

    /// Its slot of the pool, kept (cut) or cleared, and the stencil
    fn offscreen(&self, list: &DrawList) -> Option<Target<'_>> {
        let stage = self
            .jobs
            .stages
            .iter()
            .find(|stage| std::ptr::eq(&raw const stage.list, list))?;
        let mut target = Target::new(vec![self.pool], Some(&self.jobs.stencil.as_ref()?.1));

        target.layer = u32::from(stage.slot);
        target.load_colors = !stage.clear;

        Some(target)
    }
}
