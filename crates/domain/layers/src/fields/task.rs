//! Domain · fields — a model's file read into grids away from the page's thread, through the `Tasks` port
//! (`map.readGrids`). A task's input is the file (`GridsTask`): its URL, or its bytes when the page holds them. Its
//! function downloads it through the `Fetch` port and reads its grids (`fields::read`: GRIB2, classic NetCDF), given
//! back in one buffer of words (`to_words`) that the engine reads back into grids (`grids_from_words`).
//!
//! The same function runs on both hosts: in a browser on the page's decoding workers through the grid module
//! (`bindings/fields`), natively on the application's threads.

use isard_data::grids::Grid;
use isard_system::{Fetch, IntoBytes, Output, Priority, Request, Task};

/// The file a task reads
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GridsTask {
    /// At a URL, downloaded by the task
    Url(String),
    /// Its bytes, the page's own
    Bytes(Vec<u8>),
}

/// The tag of a URL in a task's bytes
const URL: u8 = 0;
/// The tag of a file's bytes
const BYTES: u8 = 1;

impl GridsTask {
    /// The task numbered `id` that reads it (`isard_system::HostedTasks::start`): asked for by the page, so before the
    /// tiles in flight
    #[must_use]
    pub fn task(&self, id: u32) -> Task {
        Task {
            id,
            input: self.to_bytes(),
            affinity: None,
            priority: Priority::High,
        }
    }

    /// The task in bytes, for the `Tasks` port: its tag, then the URL or the file
    #[must_use]
    pub fn to_bytes(&self) -> Box<[u8]> {
        let (tag, payload) = match self {
            Self::Url(url) => (URL, url.as_bytes()),
            Self::Bytes(bytes) => (BYTES, &bytes[..]),
        };
        let mut out = Vec::with_capacity(1 + payload.len());

        out.push(tag);
        out.extend_from_slice(payload);
        out.into()
    }

    /// A task read back from its bytes (`to_bytes`)
    ///
    /// # Errors
    ///
    /// Bytes empty, or not made by `to_bytes`
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        match bytes.split_first() {
            Some((&URL, url)) => String::from_utf8(url.to_vec())
                .map(Self::Url)
                .map_err(|e| format!("a grids task: {e}")),
            Some((&BYTES, file)) => Ok(Self::Bytes(file.to_vec())),
            _ => Err("a grids task: not one".to_owned()),
        }
    }
}

/// A task run (`input`: `GridsTask::to_bytes`): its file downloaded if it is at a URL, read into grids, given back in
/// words (`to_words`)
///
/// # Errors
///
/// `input` is not a task's, the download failed or found nothing, or the file is neither GRIB2 nor classic NetCDF
pub async fn download_and_read<F: Fetch<Body: IntoBytes>>(fetch: &F, input: &[u8]) -> Output {
    let file = match GridsTask::from_bytes(input)? {
        GridsTask::Bytes(bytes) => bytes,
        GridsTask::Url(url) => fetch
            .fetch(&Request::new(url.as_str()))
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("{url}: nothing there"))?
            .into_bytes(),
    };

    super::read(&file).map(|grids| to_words(&grids))
}

/// Grids in words: their bytes (`Writer`'s order: each grid's name, standard name, units, level, time, size, bounds and
/// values), the first word their length
#[must_use]
pub fn to_words(grids: &[Grid]) -> Box<[u64]> {
    let mut out = Writer(Vec::new());

    out.count(grids.len());
    for grid in grids {
        out.text(Some(&grid.name));
        out.text(grid.standard_name.as_deref());
        out.text(grid.units.as_deref());
        out.text(grid.level.as_ref().map(|(kind, _)| kind.as_str()));
        out.number(grid.level.as_ref().map_or(f64::NAN, |&(_, value)| value));
        out.number(grid.time.unwrap_or(f64::NAN));
        out.count(grid.width);
        out.count(grid.height);
        for bound in grid.bounds {
            out.number(bound);
        }
        out.count(grid.values.len());
        for value in &grid.values {
            out.0.extend_from_slice(&value.to_le_bytes());
        }
    }

    let length = out.0.len() as u64;

    out.0.resize(out.0.len().next_multiple_of(8), 0);

    std::iter::once(length)
        .chain(out.0.as_chunks::<8>().0.iter().map(|word| u64::from_le_bytes(*word)))
        .collect()
}

/// The grids of a task's words (`to_words`)
///
/// # Errors
///
/// Words cut short or not made by `to_words`
pub fn grids_from_words(words: &[u64]) -> Result<Vec<Grid>, String> {
    let (&length, words) = words.split_first().ok_or_else(cut)?;
    let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
    let bytes = bytes
        .get(..usize::try_from(length).map_err(|_| cut())?)
        .ok_or_else(cut)?;
    let mut read = Reader(bytes);
    let count = read.count()?;
    let mut grids = Vec::with_capacity(count.min(1024));

    for _ in 0..count {
        let name = read.text()?.unwrap_or_default();
        let standard_name = read.text()?;
        let units = read.text()?;
        let kind = read.text()?;
        let value = read.number()?;
        let time = Some(read.number()?).filter(|t| !t.is_nan());
        let width = read.count()?;
        let height = read.count()?;
        let bounds = [read.number()?, read.number()?, read.number()?, read.number()?];
        let length = read.count()?;
        let values = read
            .take(length.checked_mul(4).ok_or_else(cut)?)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|value| f32::from_le_bytes(*value))
            .collect();

        grids.push(Grid {
            name,
            standard_name,
            units,
            level: kind.map(|kind| (kind, value)),
            time,
            width,
            height,
            bounds,
            values,
        });
    }

    Ok(grids)
}

/// The error of words cut short
fn cut() -> String {
    "a grids task's words: cut short".to_owned()
}

/// Grids' fields written one after the other, little-endian: a count as u32, a number as f64, a text as a flag then its
/// bytes after their count
struct Writer(Vec<u8>);

impl Writer {
    fn count(&mut self, count: usize) {
        self.0.extend_from_slice(&(count as u32).to_le_bytes());
    }

    fn number(&mut self, number: f64) {
        self.0.extend_from_slice(&number.to_le_bytes());
    }

    fn text(&mut self, text: Option<&str>) {
        self.0.push(u8::from(text.is_some()));
        if let Some(text) = text {
            self.count(text.len());
            self.0.extend_from_slice(text.as_bytes());
        }
    }
}

/// The fields `Writer` wrote, read in the same order
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8], String> {
        let (taken, rest) = self.0.split_at_checked(length).ok_or_else(cut)?;

        self.0 = rest;

        Ok(taken)
    }

    fn count(&mut self) -> Result<usize, String> {
        let bytes = self.take(4)?.try_into().map_err(|_| cut())?;

        Ok(u32::from_le_bytes(bytes) as usize)
    }

    fn number(&mut self) -> Result<f64, String> {
        Ok(f64::from_le_bytes(self.take(8)?.try_into().map_err(|_| cut())?))
    }

    fn text(&mut self) -> Result<Option<String>, String> {
        if self.take(1)?[0] == 0 {
            return Ok(None);
        }

        let length = self.count()?;

        String::from_utf8(self.take(length)?.to_vec())
            .map(Some)
            .map_err(|e| format!("a grids task's words: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_reads_back_from_its_bytes() {
        for task in [
            GridsTask::Url("https://example.org/gfs.grib2".into()),
            GridsTask::Bytes(vec![1, 2, 3]),
        ] {
            assert_eq!(GridsTask::from_bytes(&task.to_bytes()), Ok(task));
        }
        assert!(GridsTask::from_bytes(&[]).is_err());
    }

    #[test]
    fn grids_read_back_from_their_words() {
        let grids = vec![
            Grid {
                name: "u10".into(),
                standard_name: Some("eastward_wind".into()),
                units: Some("m s-1".into()),
                level: Some(("heightAboveGround".into(), 10.0)),
                time: Some(1.7e12),
                width: 2,
                height: 1,
                bounds: [-5.0, 41.0, 10.0, 52.0],
                values: vec![1.5, f32::NAN],
            },
            Grid {
                name: "t".into(),
                ..Grid::default()
            },
        ];
        let back = grids_from_words(&to_words(&grids)).expect("the words read back");

        assert_eq!(back.len(), 2);
        assert_eq!(back[0].name, "u10");
        assert_eq!(back[0].standard_name.as_deref(), Some("eastward_wind"));
        assert_eq!(back[0].level, Some(("heightAboveGround".into(), 10.0)));
        assert_eq!(back[0].time, Some(1.7e12));
        assert_eq!(
            (back[0].width, back[0].height, back[0].bounds),
            (2, 1, [-5.0, 41.0, 10.0, 52.0])
        );
        assert_eq!(back[0].values[0], 1.5);
        assert!(back[0].values[1].is_nan());
        assert_eq!(
            (back[1].units.clone(), back[1].level.clone(), back[1].time),
            (None, None, None)
        );
        assert!(grids_from_words(&[]).is_err());
    }
}
