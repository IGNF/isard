//! Faults made on purpose in a symbol's drawing, for the test that compares the symbols with milsymbol's.

use super::Parts;
use super::tables::Outline;

/// A deliberate fault in a symbol's drawing. Only the test that compares the symbols with milsymbol's draws one
/// (`tests/defense_symbols.rs`), to show that its comparison refuses each of them
#[derive(Clone, Copy, Debug)]
pub enum Fault {
    /// The icon without its shape of this rank
    IconShapeMissing(usize),
    /// The icon's text of this rank without its last letter
    LetterMissing(usize),
    /// The modifier (echelon, headquarters' staff, task force) not drawn, its room in the image kept
    ModifierMissing,
    /// Every fill of the first color painted in the second
    Fill([u8; 4], [u8; 4]),
    /// The field of this rank not written, the room it takes in the image kept
    FieldMissing(usize),
    /// The field of this rank written a line lower, as on the next field's line
    FieldMisplaced(usize),
}

impl Fault {
    /// The fault made in a symbol's parts; none when they have nothing it would change
    pub(super) fn spoil(self, parts: &mut Parts) -> Option<()> {
        let [_, icon, modifier, _, fields] = parts;

        match self {
            Self::IconShapeMissing(rank) => {
                let icon = icon.as_mut()?;

                if rank < icon.before.len() {
                    icon.before.remove(rank);
                } else {
                    let rank = rank - icon.before.len();

                    (rank < icon.after.len()).then(|| icon.after.remove(rank))?;
                }
            }
            Self::LetterMissing(rank) => {
                let icon = icon.as_mut()?;
                let text = icon
                    .before
                    .iter_mut()
                    .chain(&mut icon.after)
                    .filter_map(|shape| match &mut shape.outline {
                        Outline::Text(text) => Some(text),
                        _ => None,
                    })
                    .nth(rank)?;

                text.string.pop()?;
            }
            Self::ModifierMissing => {
                let modifier = modifier.as_mut()?;

                (!(modifier.before.is_empty() && modifier.after.is_empty())).then_some(())?;
                modifier.before.clear();
                modifier.after.clear();
            }
            Self::Fill(from, to) => {
                let mut painted = false;

                for part in parts.iter_mut().flatten() {
                    for shape in part.before.iter_mut().chain(&mut part.after) {
                        if shape.fill == Some(from) {
                            shape.fill = Some(to);
                            painted = true;
                        }
                    }
                }

                painted.then_some(())?;
            }
            Self::FieldMissing(rank) => {
                let fields = fields.as_mut()?;

                (rank < fields.after.len()).then(|| fields.after.remove(rank))?;
            }
            Self::FieldMisplaced(rank) => {
                let Outline::Text(text) = &mut fields.as_mut()?.after.get_mut(rank)?.outline else {
                    return None;
                };

                text.y += text.size;
            }
        }

        Some(())
    }
}
