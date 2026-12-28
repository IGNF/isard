//! A layer's targets off the frame that the GPU refused to make (a canvas past its largest texture): not asked for
//! again each frame at the same size, and said once by the layer.

/// The size a target was last refused at, and why until it is said
#[derive(Debug, Default)]
pub struct Refusal {
    size: Option<(u32, u32)>,
    reason: Option<String>,
}

impl Refusal {
    /// What `make` makes at `size` (device pixels); None when it is refused, now or at this size before: `make` is then
    /// not called again until the size changes
    pub fn make<T>(&mut self, size: (u32, u32), make: impl FnOnce() -> Result<T, String>) -> Option<T> {
        if self.size == Some(size) {
            return None;
        }

        match make() {
            Ok(target) => {
                self.size = None;

                Some(target)
            }
            Err(reason) => {
                self.size = Some(size);
                self.reason = Some(reason);

                None
            }
        }
    }

    /// Why the last target was refused, given once: for the layer to report
    pub fn take(&mut self) -> Option<String> {
        self.reason.take()
    }
}

#[cfg(test)]
mod tests {
    use super::Refusal;

    #[test]
    fn a_target_refused_is_said_once_and_asked_for_again_at_another_size_only() {
        let mut refusal = Refusal::default();
        let mut asked = 0;
        let mut make = |refusal: &mut Refusal, size: (u32, u32)| {
            refusal.make(size, || {
                asked += 1;
                if size.0 > 8192 {
                    Err("too large".to_owned())
                } else {
                    Ok(size)
                }
            })
        };

        assert_eq!(make(&mut refusal, (9000, 10)), None);
        assert_eq!(refusal.take().as_deref(), Some("too large"));
        assert_eq!(make(&mut refusal, (9000, 10)), None);
        assert_eq!(refusal.take(), None);
        assert_eq!(make(&mut refusal, (800, 10)), Some((800, 10)));
        assert_eq!(make(&mut refusal, (9000, 10)), None);
        assert_eq!(refusal.take().as_deref(), Some("too large"));
        assert_eq!(asked, 3);
    }
}
