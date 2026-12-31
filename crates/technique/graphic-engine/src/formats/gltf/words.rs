//! A mesh in one buffer of 8-byte words, for a thread or a worker to hand over in one piece (`Mesh::to_words`), read
//! back by the engine (`Mesh::from_words`): its anchor, its primitives (positions, texture coordinates, triangles,
//! image and its wrap, color, features, skins, morph targets), its encoded images and their media types, its points,
//! its Gaussian splats, its rig, the features its property table lists. A model layer draws its triangles only; a 3D
//! tile draws its points and splats too. The numbers are in the machine's own byte order: the words are read on the
//! machine that wrote them.

use super::animation::Rig;
use super::{Mesh, MorphTargets, Points, Primitive, Splats};
use glam::DVec3;
use isard_rhi::memory::Wrap;

impl Mesh {
    /// The mesh in one buffer of 8-byte words, `from_words` reading it back
    #[must_use]
    pub fn to_words(&self) -> Box<[u64]> {
        let mut out = Writer::default();

        out.numbers(&self.anchor.to_array());
        out.count(self.primitives.len());
        for p in &self.primitives {
            out.numbers(&p.positions);
            out.numbers(&p.uvs);
            out.numbers(&p.indices);
            out.u32(p.image.map_or(NONE, |i| i as u32));
            for wrap in p.wrap {
                out.u32(wrap.number());
            }
            out.numbers(&p.color);
            out.optional(p.features.as_deref(), Writer::numbers);
            out.optional(p.skin.as_deref(), |out, skin| {
                out.count(skin.len());
                for (joints, weights) in skin {
                    out.put(bytemuck::cast_slice(joints));
                    out.put(bytemuck::cast_slice(weights));
                }
            });
            out.optional(p.morph.as_ref(), |out, morph| {
                out.u32(morph.set);
                out.count(morph.offsets.len());
                for target in &morph.offsets {
                    out.numbers(target);
                }
            });
        }
        out.count(self.images.len());
        for (bytes, mime) in &self.images {
            out.numbers(mime.as_bytes());
            out.numbers(bytes);
        }
        out.count(self.points.len());
        for points in &self.points {
            out.numbers(&points.positions);
            out.numbers(&points.colors);
            out.numbers(&points.normals);
        }
        out.count(self.splats.len());
        for splats in &self.splats {
            out.numbers(&splats.positions);
            out.numbers(&splats.covariances);
            out.numbers(&splats.colors);
        }
        out.optional(self.rig.as_ref().map(Rig::to_bytes).as_deref(), Writer::numbers);
        out.count(self.listed_features);

        out.words.into_boxed_slice()
    }

    /// A mesh read back from its words (`to_words`)
    ///
    /// # Errors
    ///
    /// Words cut short or not made by `to_words`
    pub fn from_words(words: &[u64]) -> Result<Self, String> {
        let mut r = Reader {
            bytes: bytemuck::cast_slice(words),
            at: 0,
        };
        let anchor = r.numbers::<f64>()?;
        let anchor = DVec3::from_slice(anchor.get(..3).ok_or("a mesh's words: no anchor")?);
        let mut primitives = Vec::new();

        for _ in 0..r.u32()? {
            let positions = r.numbers()?;
            let uvs = r.numbers::<f32>()?.into();
            let indices = r.numbers::<u32>()?.into();
            let image = Some(r.u32()?).filter(|&i| i != NONE).map(|i| i as usize);
            let wrap = [r.wrap()?, r.wrap()?];
            let color = r
                .numbers::<f32>()?
                .try_into()
                .map_err(|_| "a mesh's words: a color of 4 numbers expected")?;
            let features = r.optional(Reader::numbers::<f32>)?.map(Into::into);
            let skin = r.optional(|r| (0..r.u32()?).map(|_| Ok((r.u16x4()?, r.u16x4()?))).collect())?;
            let morph = r.optional(|r| {
                let set = r.u32()?;
                let offsets = (0..r.u32()?).map(|_| r.numbers()).collect::<Result<_, _>>()?;

                Ok(MorphTargets { set, offsets })
            })?;

            primitives.push(Primitive {
                positions,
                uvs,
                indices,
                image,
                wrap,
                color,
                features,
                skin,
                morph,
            });
        }

        let images = (0..r.u32()?)
            .map(|_| {
                let mime = String::from_utf8(r.numbers()?).map_err(|e| format!("a mesh's image: {e}"))?;

                Ok((r.numbers::<u8>()?.into(), mime))
            })
            .collect::<Result<_, String>>()?;
        let points = (0..r.u32()?)
            .map(|_| {
                Ok(Points {
                    positions: r.numbers()?,
                    colors: r.numbers()?,
                    normals: r.numbers()?,
                })
            })
            .collect::<Result<_, String>>()?;
        let splats = (0..r.u32()?)
            .map(|_| {
                Ok(Splats {
                    positions: r.numbers()?,
                    covariances: r.numbers()?,
                    colors: r.numbers()?,
                })
            })
            .collect::<Result<_, String>>()?;
        let rig = r.optional(|r| Rig::from_bytes(&r.numbers::<u8>()?))?;
        let listed_features = r.u32()? as usize;

        Ok(Self {
            anchor,
            primitives,
            images,
            points,
            splats,
            rig,
            listed_features,
        })
    }
}

/// A length or index that is none (an absent array, a primitive without image)
const NONE: u32 = u32::MAX;

/// Words being written: each array its length as a u32, then its numbers, the bytes straight into the words
#[derive(Default)]
struct Writer {
    words: Vec<u64>,
    /// Bytes written, the last word padded with zeros
    length: usize,
}

impl Writer {
    fn put(&mut self, bytes: &[u8]) {
        let end = self.length + bytes.len();

        self.words.resize(end.div_ceil(8), 0);
        bytemuck::cast_slice_mut::<u64, u8>(&mut self.words)[self.length..end].copy_from_slice(bytes);
        self.length = end;
    }

    fn u32(&mut self, n: u32) {
        self.put(&n.to_ne_bytes());
    }

    fn count(&mut self, n: usize) {
        self.u32(n as u32);
    }

    /// An array: its length, then its numbers
    fn numbers<T: bytemuck::Pod>(&mut self, numbers: &[T]) {
        self.count(numbers.len());
        self.put(bytemuck::cast_slice(numbers));
    }

    /// `value` written by `write` after a 1, or a `NONE` alone
    fn optional<T: ?Sized>(&mut self, value: Option<&T>, write: impl FnOnce(&mut Self, &T)) {
        match value {
            Some(value) => {
                self.u32(1);
                write(self, value);
            }
            None => self.u32(NONE),
        }
    }
}

/// Words being read, as bytes
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8], String> {
        let taken = self
            .at
            .checked_add(length)
            .and_then(|end| self.bytes.get(self.at..end))
            .ok_or("a mesh's words cut short")?;

        self.at += length;

        Ok(taken)
    }

    fn u32(&mut self) -> Result<u32, String> {
        Ok(bytemuck::pod_read_unaligned(self.take(4)?))
    }

    fn wrap(&mut self) -> Result<Wrap, String> {
        Wrap::from_number(self.u32()?).ok_or_else(|| "a mesh's words: a wrap of none".into())
    }

    /// An array written by `Writer::numbers`
    fn numbers<T: bytemuck::Pod>(&mut self) -> Result<Vec<T>, String> {
        let length = self.u32()? as usize;
        let size = length
            .checked_mul(size_of::<T>())
            .ok_or("a mesh's words: a length that overflows")?;

        Ok(bytemuck::pod_collect_to_vec(self.take(size)?))
    }

    fn u16x4(&mut self) -> Result<[u16; 4], String> {
        Ok(bytemuck::pod_read_unaligned(self.take(8)?))
    }

    /// What `Writer::optional` wrote
    fn optional<T>(&mut self, read: impl FnOnce(&mut Self) -> Result<T, String>) -> Result<Option<T>, String> {
        match self.u32()? {
            NONE => Ok(None),
            _ => read(self).map(Some),
        }
    }
}
