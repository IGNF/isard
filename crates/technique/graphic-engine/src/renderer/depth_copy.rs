//! What is under a screen point, at once: a GPU reads nothing back without waiting for it, so the camera's depth of the
//! solid scene (`graph::Targets::camera_depth`: its depth packed in a color) is copied, one pixel in `STEP` CSS pixels
//! each way, into a small target (`Material::DepthCopy`, the graph's `Id::DepthCopy`), read back through the GPU's
//! memory (`Gpu::read`) a frame or two later: the last copy, with the view it was drawn with, answers at once (the
//! camera's pivot and grab). Not at every frame: none while the camera moves (a drag's grab and
//! pivot are taken where it starts, the camera still), one when it stops (a frame asked for then, `Due::Later`), then
//! every `COPY_MS` at most while the scene still changes under it (tiles arriving). Any backend's: the copy is a list,
//! its reads the memory's.
//!
//! Technique level: `View` is the caller's camera view, kept with the copy and handed back with its depth, never read
//! here.

use super::draw::{Bindings, Draw, DrawList, Material, Mesh, Pass, Passes, Resources, Span};
use super::graph::{Listed, Target};
use isard_rhi::memory::{Buffer, Gpu, Group, Handle, Image, Object, Read, TargetFormat};

/// CSS pixels between the pixels copied, each way
pub const STEP: f64 = 4.0;
/// Copies on their way back at most: past them, a frame copies nothing
const BUFFERS: usize = 3;
/// A copy at most this often while the camera is still and the scene changes (ms)
const COPY_MS: f64 = 500.0;
/// A frame asked for this long after a frame of a move (ms), past the camera's moving time: the copy of the view it
/// stopped on, soon enough for a drag starting there (its grab and pivot read it)
pub const STOPPED_MS: f64 = 150.0;

/// A copy read back: the view it was drawn with, its size, `step` device pixels a pixel, its pixels (the depth's 24
/// bits, alpha 0 where nothing was drawn)
struct Copy<View> {
    view: View,
    size: (u32, u32),
    step: u32,
    pixels: Vec<[u8; 4]>,
}

/// What a copy was drawn with: the view, its size, its step (device pixels a texel)
type Copied<View> = (View, (u32, u32), u32);

/// The latest of `reads` (in the order they were asked) that `take` has the bytes of: what it was made with and its
/// bytes. It is taken out with those asked before it, answered or not: an answer is given once, a read left after its
/// own would wait for ever. The failed ones are let go
fn latest<R, Made>(
    reads: &mut Vec<(R, Made)>,
    mut take: impl FnMut(&R) -> Option<Result<Vec<u8>, String>>,
) -> Option<(Made, Vec<u8>)> {
    for k in (0..reads.len()).rev() {
        match take(&reads[k].0) {
            Some(Ok(bytes)) => return reads.drain(..=k).next_back().map(|(_, made)| (made, bytes)),
            Some(Err(_)) => {
                reads.remove(k);
            }
            None => {}
        }
    }

    None
}

/// What a frame does about the copy (`DepthCopy::prepare`)
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Due {
    /// It copies the camera's depth: its list drawn (the graph's node), read back
    Copy,
    /// Nothing; a frame wanted at this time (ms, the clock of the frame's `now`): the camera may stop meanwhile, its
    /// view to copy
    Later(f64),
    /// Nothing
    No,
}

/// The copies of the camera's depth: the step's uniforms, the small target and its size, the camera's depth it reads
/// this frame, the copies on their way back, the last one read, when the last was made
pub struct DepthCopy<View> {
    uniforms: Buffer,
    target: Option<(Image, (u32, u32))>,
    /// The camera's depth read this frame: set while this frame copies
    reading: Option<Object>,
    reads: Vec<(Read, Copied<View>)>,
    last: Option<Copy<View>>,
    timing: Timing,
    list: DrawList,
}

impl<View: Clone> DepthCopy<View> {
    /// Its uniforms in `gpu`'s memory, nothing copied yet
    #[must_use]
    pub fn new(gpu: &dyn Gpu) -> Self {
        Self {
            uniforms: gpu.uniforms(16),
            target: None,
            reading: None,
            reads: Vec::new(),
            last: None,
            timing: Timing::default(),
            list: DrawList::default(),
        }
    }

    /// Reads the copies the GPU's memory has back: the latest becomes the last copy, those before it let go
    pub fn poll(&mut self, gpu: &dyn Gpu) {
        if let Some(((view, size, step), bytes)) = latest(&mut self.reads, |read| gpu.take(read)) {
            self.last = Some(Copy {
                view,
                size,
                step,
                pixels: bytes.as_chunks::<4>().0.to_vec(),
            });
        }
    }

    /// Whether this frame copies the camera's `depth` (its canvas's `size`, drawn with `view` at `pixel_ratio`): none
    /// while the camera moves (`moving`), the first frame it is still, then every `COPY_MS` at most (`now`, ms). Its
    /// list, its target and its read back made when it copies (answered a frame or two later, `poll`)
    ///
    /// # Errors
    ///
    /// No target of the copy's size in `gpu`'s memory
    pub fn prepare(
        &mut self,
        gpu: &dyn Gpu,
        (depth, size): (Object, (u32, u32)),
        (view, pixel_ratio): (&View, f64),
        (now, moving): (f64, bool),
    ) -> Result<Due, String> {
        self.reading = None;
        self.list.clear(Passes::NONE.with(Pass::Offscreen));

        // As many copies on their way back as there may be: asked again once one is read
        if !moving && self.reads.len() >= BUFFERS {
            return Ok(Due::Later(now + STOPPED_MS));
        }

        let due = self.timing.due(now, moving);

        if due != Due::Copy {
            return Ok(due);
        }

        let step = (STEP * pixel_ratio).round().max(1.0) as u32;
        let small = (size.0.div_ceil(step), size.1.div_ceil(step));

        if self.target.as_ref().is_none_or(|(_, s)| *s != small) {
            self.target = Some((gpu.target(TargetFormat::Packed, small)?, small));
        }
        gpu.write(&self.uniforms, 0, bytemuck::cast_slice(&[step, 0, 0, 0]));
        self.reading = Some(depth);
        // Read back once the frame is drawn: wgpu copies its reads at the frame's end, Metal when one is taken
        if let Some((image, _)) = &self.target {
            self.reads
                .push((gpu.read(image, (0, 0, small.0, small.1)), (view.clone(), small, step)));
        }
        self.list.push_spans(
            Material::DepthCopy,
            (Handle(0), Handle(0)),
            [Span::instances((0, 1), (0, 3))],
        );

        Ok(Due::Copy)
    }

    /// Its list of the frame, drawn off the frame into its target (`Resources::offscreen`): empty unless it copies
    #[must_use]
    pub fn list(&self) -> &DrawList {
        &self.list
    }

    /// Its list and what its handles name, as the frame's walk takes them
    #[must_use]
    pub fn listed(&self) -> Listed<'_> {
        (&self.list, self as &dyn Resources).into()
    }

    /// The last copy's depth (0 to 1) under a device pixel, and the view it was drawn with; None where nothing was
    /// drawn
    #[must_use]
    pub fn depth_at(&self, (x, y): (f64, f64)) -> Option<(f64, &View)> {
        let copy = self.last.as_ref()?;
        let step = f64::from(copy.step);
        let (i, j) = ((x / step).floor(), (y / step).floor());

        if i < 0.0 || j < 0.0 || i >= f64::from(copy.size.0) || j >= f64::from(copy.size.1) {
            return None;
        }

        let pixel = *copy.pixels.get(j as usize * copy.size.0 as usize + i as usize)?;

        unpack_depth(pixel).map(|depth| (depth, &copy.view))
    }

    /// Forgets the last copy (nothing drawn into the scene's depth any more)
    pub fn forget(&mut self) {
        self.last = None;
    }
}

/// When the copies are made: when the last was (ms), whether the camera has moved since (one more is made when it
/// stops), when the frame asked for is due (`Due::Later`: a later one once that time is past, as long as it moves)
struct Timing {
    copied: (f64, bool),
    asked: f64,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            copied: (f64::NEG_INFINITY, false),
            asked: f64::NEG_INFINITY,
        }
    }
}

impl Timing {
    /// Whether this frame copies: none while the camera moves, the first frame it is still, then every `COPY_MS` at
    /// most. A frame of a move asks for one `STOPPED_MS` later, the time asked for moved on once it is past: the frame
    /// that finds the camera still copies the view it stopped on (a still map draws no frame of its own), however long
    /// the move (a throw's glide outlasting a first frame asked for). Every frame of the move asks, for the same time
    /// until it is past: a host may keep only the earliest of the frames asked of it, and an earlier one drops this one
    fn due(&mut self, now: f64, moving: bool) -> Due {
        let (at, moved) = self.copied;

        if !moving && (moved || now - at >= COPY_MS) {
            self.copied = (now, false);

            return Due::Copy;
        }
        if !moving {
            return Due::No;
        }
        self.copied.1 = true;
        if now >= self.asked {
            self.asked = now + STOPPED_MS;
        }

        Due::Later(self.asked)
    }
}

impl<View> Resources for DepthCopy<View> {
    fn mesh(&self, _: &Draw) -> Option<Mesh<'_>> {
        // Over the screen, no buffers
        Some(Mesh {
            vertices: None,
            indices: None,
            instances: None,
            more: None,
            short: false,
        })
    }

    fn bindings(&self, _: &Draw) -> Option<Bindings<'_>> {
        Some(Bindings::DepthCopy {
            copy: Group::new(&self.uniforms, &[Some(self.reading?)]),
        })
    }

    fn offscreen(&self, list: &DrawList) -> Option<Target<'_>> {
        let (image, _) = self.target.as_ref()?;

        (std::ptr::eq(list, &raw const self.list) && self.reading.is_some()).then(|| Target::new(vec![image], None))
    }
}

/// The depth (0 to 1) a pixel of a scene's depth holds (`TargetFormat::Packed`: its 24 bits in red, green and blue),
/// None where nothing was drawn (alpha 0)
#[must_use]
pub fn unpack_depth([r, g, b, a]: [u8; 4]) -> Option<f64> {
    (a > 127).then(|| f64::from(u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16)) / 16_777_215.0)
}

#[cfg(test)]
mod tests {
    use super::{Due, Timing, latest, unpack_depth};

    #[test]
    fn a_pixel_holds_its_depth_in_24_bits_or_nothing() {
        assert_eq!(unpack_depth([0, 0, 0, 0]), None);
        assert_eq!(unpack_depth([255, 255, 255, 255]), Some(1.0));
        assert!((unpack_depth([0, 0, 128, 255]).unwrap_or(0.0) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn a_later_copy_answered_lets_go_of_those_asked_before_it() {
        // The second and the fourth answered, each once; the third failed
        let mut answers = [
            None,
            Some(Ok(vec![2])),
            Some(Err("lost".to_owned())),
            Some(Ok(vec![4])),
            None,
        ];
        let mut reads: Vec<(usize, u32)> = (0..5).map(|k| (k, 10 * (k as u32 + 1))).collect();

        assert_eq!(latest(&mut reads, |&k| answers[k].take()), Some((40, vec![4])));
        assert_eq!(
            reads,
            [(4, 50)],
            "one kept there would wait for an answer already given"
        );
        assert_eq!(latest(&mut reads, |&k| answers[k].take()), None);
        assert_eq!(reads.len(), 1);
    }

    #[test]
    fn copied_still_then_every_half_second_a_frame_asked_again_while_it_moves() {
        let mut copy = Timing::default();

        assert_eq!(copy.due(0.0, false), Due::Copy);
        assert_eq!(copy.due(100.0, false), Due::No);
        assert_eq!(copy.due(600.0, false), Due::Copy);
        // Moving: a frame asked for, at the same time by every move until it is past, then at a later one (a glide
        // outlasting it); the first still frame copies
        assert_eq!(copy.due(700.0, true), Due::Later(850.0));
        assert_eq!(copy.due(710.0, true), Due::Later(850.0));
        assert_eq!(copy.due(860.0, true), Due::Later(1010.0));
        assert_eq!(copy.due(1000.0, true), Due::Later(1010.0));
        assert_eq!(copy.due(1020.0, true), Due::Later(1170.0));
        assert_eq!(copy.due(1030.0, false), Due::Copy);
        assert_eq!(copy.due(1040.0, false), Due::No);
    }

    #[test]
    fn the_stopped_view_is_copied_by_a_host_keeping_its_earliest_wake_alone() {
        let mut copy = Timing::default();
        // Another wake (a vector tile's request) is due before the one the camera's last move asks for
        let mut pending = Some(80.0);
        let keep_earliest = |pending: Option<f64>, due: Due| match (pending, due) {
            (Some(wake), Due::Later(at)) => Some(f64::min(wake, at)),
            (None, Due::Later(at)) => Some(at),
            (pending, _) => pending,
        };

        assert_eq!(copy.due(-600.0, false), Due::Copy);
        // The last move is at 0: the camera counts as moving until 100
        pending = keep_earliest(pending, copy.due(0.0, true));

        let mut copied = false;

        while let Some(now) = pending.take() {
            let due = copy.due(now, now < 100.0);

            copied |= due == Due::Copy;
            pending = keep_earliest(pending, due);
        }
        assert!(copied, "no frame left to copy the view the camera stopped on");
    }
}
