//! A 3D Tiles layer's changes of level faded (the engine's `loading: 'smooth'`, as the rasters' tiles fade in): a
//! tile that comes fades in, one that goes stays drawn while it fades out, both dithered (each pixel drawn or not, the depth kept
//! right). A parent replaced by its children fades out as they fade in, over the same pixels the other way round:
//! drawn as a stand-in (the stencil), it shows only where they are not drawn yet. Zooming out, the children fade out
//! where their parent is not drawn yet. Without a fade (`loading: 'immediate'`), the tiles change at once.

use std::collections::HashSet;

/// A tile fading: when (ms) it began, and whether it fades out
#[derive(Clone, Copy, Debug, PartialEq)]
struct Fade {
    start: f64,
    out: bool,
}

/// The tiles fading in and out, from the tiles drawn frame after frame
#[derive(Default)]
pub struct Fades {
    /// A few dozen at most, the tiles of a change of level
    fading: Vec<(usize, Fade)>,
    /// The tiles drawn in the last frame
    shown: HashSet<usize>,
    /// The frame's time and the fade's length (ms)
    now: f64,
    duration: f64,
}

impl Fades {
    /// After a frame's selection: `drawn` its tiles (selected and stand-ins), `can_leave` whether a tile no longer
    /// drawn can stay a while (loaded, without splats: these are blended, not dithered); `now` and `duration` in ms.
    /// Whether some tiles still fade (frames to draw)
    pub fn update(
        &mut self,
        drawn: impl IntoIterator<Item = usize>,
        can_leave: impl Fn(usize) -> bool,
        now: f64,
        duration: f64,
    ) -> bool {
        let drawn: HashSet<usize> = drawn.into_iter().collect();

        (self.now, self.duration) = (now, duration);

        if duration <= 0.0 {
            self.fading.clear();
            self.shown = drawn;

            return false;
        }

        // Turning back: the fade the other way from as far as it went (no jump)
        let turn = |fade: Option<Fade>, out: bool| {
            let done = fade.map_or(1.0, |f| ((now - f.start) / duration).clamp(0.0, 1.0));

            Fade {
                start: now - (1.0 - done) * duration,
                out,
            }
        };

        let came: Vec<usize> = drawn.difference(&self.shown).copied().collect();
        let went: Vec<usize> = self.shown.difference(&drawn).copied().collect();

        for tile in came {
            let fade = self.get(tile);
            let start = if fade.is_some_and(|f| f.out) {
                turn(fade, false)
            } else {
                Fade { start: now, out: false }
            };

            self.set(tile, Some(start));
        }
        for tile in went {
            let fade = can_leave(tile).then(|| turn(self.get(tile).filter(|f| !f.out), true));

            self.set(tile, fade);
        }

        self.fading.retain(|&(tile, f)| {
            now - f.start < duration
                && (if f.out {
                    !drawn.contains(&tile) && can_leave(tile)
                } else {
                    drawn.contains(&tile)
                })
        });
        self.shown = drawn;

        !self.fading.is_empty()
    }

    /// A tile's fade, if it fades
    fn get(&self, tile: usize) -> Option<Fade> {
        self.fading.iter().find(|(t, _)| *t == tile).map(|&(_, f)| f)
    }

    /// Sets a tile's fade, or ends it
    fn set(&mut self, tile: usize, fade: Option<Fade>) {
        self.fading.retain(|(t, _)| *t != tile);
        self.fading.extend(fade.map(|f| (tile, f)));
    }

    /// The tiles no longer selected, still drawn while they fade out
    pub fn leaving(&self) -> impl Iterator<Item = usize> + '_ {
        self.fading.iter().filter(|(_, f)| f.out).map(|&(tile, _)| tile)
    }

    /// A tile's fade for its uniforms (`tiles3d.wgsl`'s `faded`): 0 drawn whole, t (0 to 1) fading in, the share of its
    /// pixels drawn; -t fading out, the share of its pixels no longer drawn
    #[must_use]
    pub fn weight(&self, tile: usize) -> f32 {
        self.get(tile).map_or(0.0, |f| {
            let t = ((self.now - f.start) / self.duration).clamp(0.0, 1.0) as f32;

            if f.out { -t } else { t.max(f32::MIN_POSITIVE) }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: f64 = 200.0;

    #[test]
    fn a_parent_fades_out_as_its_children_fade_in() {
        let mut fades = Fades::default();

        // The first tile fades in from nothing
        assert!(fades.update([0], |_| true, 0.0, MS));
        assert!(fades.weight(0) > 0.0 && fades.weight(0) < 1e-6);
        // The parent's fade in over
        assert!(!fades.update([0], |_| true, 1000.0, MS));
        assert!(fades.weight(0).abs() < f32::EPSILON);

        // Its children replace it
        assert!(fades.update([1, 2], |_| true, 1100.0, MS));
        fades.update([1, 2], |_| true, 1150.0, MS);
        assert!((fades.weight(1) - 0.25).abs() < 1e-6);
        assert!((fades.weight(0) + 0.25).abs() < 1e-6);
        assert_eq!(fades.leaving().collect::<Vec<_>>(), [0]);

        // Over: the children whole, the parent gone
        assert!(!fades.update([1, 2], |_| true, 1300.0, MS));
        assert_eq!(fades.weight(1), 0.0);
        assert_eq!(fades.leaving().count(), 0);
    }

    #[test]
    fn a_tile_turning_back_goes_on_from_where_it_was() {
        let mut fades = Fades::default();

        fades.update([0], |_| true, 0.0, MS);
        fades.update([0], |_| true, 1000.0, MS);
        // Fading out a quarter of the way, then selected again: three quarters drawn, fading in from there
        fades.update([], |_| true, 1000.0, MS);
        fades.update([], |_| true, 1050.0, MS);
        fades.update([0], |_| true, 1050.0, MS);
        assert!((fades.weight(0) - 0.75).abs() < 1e-6);
    }

    #[test]
    fn unloaded_tiles_and_no_fade_change_at_once() {
        let mut fades = Fades::default();

        fades.update([0], |_| false, 0.0, MS);
        fades.update([1], |_| false, 1000.0, MS);
        assert_eq!(fades.leaving().count(), 0);

        // `loading: 'immediate'`
        assert!(!fades.update([2], |_| true, 2000.0, 0.0));
        assert_eq!(fades.weight(2), 0.0);
        assert_eq!(fades.leaving().count(), 0);
    }
}
