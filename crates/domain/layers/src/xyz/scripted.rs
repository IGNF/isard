//! A raster host for tests (`Scripted`): each URL answers as the test says, and the time goes on when the test says
//! (`pass`), so that timeouts of ten seconds are tried at once.

use super::grid::GridSource;
use super::host::{FetchFailure, GivesGrid, RasterHost, TileRequest, status};
use super::native::{Abort, Image, TileLoader};
use isard_system::native::local;
use std::cell::RefCell;
use std::collections::HashMap;
use std::task::Poll;

/// What the server does with the requests of a URL
#[derive(Clone)]
pub(crate) enum Answer {
    /// Never answers, even aborted
    Hangs,
    /// Answers at once, its body in after so many milliseconds
    Body(f64, Vec<u8>),
    /// An error status
    Status(u16),
}

#[derive(Default)]
struct Script {
    now: f64,
    answers: HashMap<String, Answer>,
    /// The answer to every other URL
    otherwise: Option<Answer>,
    asked: Vec<String>,
    /// The map each tile of a file was read by, in order
    readers: Vec<&'static str>,
    said: Vec<String>,
}

thread_local! {
    static SCRIPT: RefCell<Script> = RefCell::default();
}

/// The requests of `url` answered so from now on
pub(crate) fn answer(url: &str, answer: Answer) {
    SCRIPT.with(|script| script.borrow_mut().answers.insert(url.to_owned(), answer));
}

/// The requests of every URL without an answer of its own answered so from now on
pub(crate) fn answer_all(answer: Answer) {
    SCRIPT.with(|script| script.borrow_mut().otherwise = Some(answer));
}

/// The URLs asked for, in order
pub(crate) fn asked() -> Vec<String> {
    SCRIPT.with(|script| script.borrow().asked.clone())
}

/// The map each tile of a file was read by, in order
pub(crate) fn readers() -> Vec<&'static str> {
    SCRIPT.with(|script| script.borrow().readers.clone())
}

/// What was said on the console
pub(crate) fn said() -> Vec<String> {
    SCRIPT.with(|script| script.borrow().said.clone())
}

/// `ms` milliseconds go by, the tasks run before and after as far as they go
pub(crate) fn pass(ms: f64) {
    // A task that wakes another only runs it at the next turn
    let run = || {
        for _ in 0..10 {
            local::run_tasks();
        }
    };

    run();
    SCRIPT.with(|script| script.borrow_mut().now += ms);
    run();
}

pub(crate) struct Scripted;

impl GivesGrid<Scripted> for GridSource<Scripted> {
    fn grid(self) -> Option<Self> {
        Some(self)
    }
}

impl RasterHost for Scripted {
    type Image = Image;
    type Encoded = Vec<u8>;
    type Abort = Abort;
    type TileLoader = TileLoader;
    type SourceGrid = GridSource<Self>;
    /// The name of the map whose page reads the tiles
    type Decoders = &'static str;

    fn now() -> f64 {
        SCRIPT.with(|script| script.borrow().now)
    }

    fn sleep(ms: f64) -> impl Future<Output = ()> {
        let until = Self::now() + ms;

        std::future::poll_fn(move |_| {
            if Self::now() >= until {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
    }

    fn spawn(task: impl Future<Output = ()> + 'static) {
        local::spawn(task);
    }

    fn warn(message: &str) {
        SCRIPT.with(|script| script.borrow_mut().said.push(message.to_owned()));
    }

    fn error(message: &str) {
        Self::warn(message);
    }

    async fn fetch_bytes(request: &TileRequest<'_, Self>) -> Result<Vec<u8>, FetchFailure> {
        let answer = SCRIPT.with(|script| {
            let mut script = script.borrow_mut();

            script.asked.push(request.url.to_owned());
            script
                .answers
                .get(request.url)
                .or(script.otherwise.as_ref())
                .cloned()
                .expect("an answer to each URL asked for")
        });

        match answer {
            Answer::Hangs => std::future::pending().await,
            Answer::Body(ms, bytes) => {
                request.responded.set(true);
                Self::sleep(ms).await;

                Ok(bytes)
            }
            Answer::Status(code) => {
                request.responded.set(true);
                status(request.url, code)?;

                Ok(Vec::new())
            }
        }
    }

    async fn fetch_encoded_image(request: &TileRequest<'_, Self>, _: &[(u32, u64)]) -> Result<Vec<u8>, FetchFailure> {
        Self::fetch_bytes(request).await
    }

    #[expect(clippy::unused_async_trait_impl, reason = "decoded at once")]
    async fn decode_image(
        _: Vec<u8>,
        size: u32,
        _: Option<&&'static str>,
        _: &Abort,
    ) -> Result<(Image, Option<Vec<u8>>), FetchFailure> {
        blank(size, size).map(|image| (image, None))
    }

    #[expect(clippy::unused_async_trait_impl, reason = "decoded at once")]
    async fn decode_sized(_: Vec<u8>, (width, height): (u32, u32), _: &Abort) -> Result<Image, FetchFailure> {
        blank(width, height)
    }

    #[expect(clippy::unused_async_trait_impl, reason = "decoded at once")]
    async fn decode_pixels(_: Vec<u8>, side: u32, _: &&'static str, _: &Abort) -> Result<Vec<u8>, FetchFailure> {
        Ok(vec![0; side as usize * side as usize * 4])
    }

    #[expect(clippy::unused_async_trait_impl, reason = "no COG among the tests' sources")]
    async fn cog_image(
        request: &TileRequest<'_, Self>,
        _: Option<&super::cog::Colors>,
    ) -> Result<Image, FetchFailure> {
        SCRIPT.with(|script| script.borrow_mut().readers.push(request.decoders));

        Err(FetchFailure::Missing)
    }

    #[expect(clippy::unused_async_trait_impl, reason = "no COG among the tests' sources")]
    async fn file_values(_: &TileRequest<'_, Self>) -> Result<super::cog::TileValues, FetchFailure> {
        Err(FetchFailure::Missing)
    }
}

/// A transparent image
fn blank(width: u32, height: u32) -> Result<Image, FetchFailure> {
    Image::new(width, height, vec![0; width as usize * height as usize * 4]).ok_or(FetchFailure::Transient)
}
