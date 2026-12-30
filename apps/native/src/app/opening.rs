//! The layers of the command line whose files are read before they can be added (a NITF file, photos, videos, the plans'
//! glyphs): read each on a thread of its own, the window answering meanwhile, and added to the map on the window's, in
//! the order they were asked for, whichever is in first

use super::backend::NativeBackend;
use super::native_map::NativeMap;
use super::network::Wake;
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// What adds a layer to the map once what it is made from is read
pub(super) type Add<B> = Box<dyn FnOnce(&mut NativeMap<B>) -> Result<(), String> + Send>;

/// The layers not added yet, in their order
pub(super) struct Opening<B: NativeBackend> {
    layers: VecDeque<Receiver<Result<Add<B>, String>>>,
    /// Called once a file is read
    wake: Wake,
}

impl<B: NativeBackend> Opening<B> {
    pub(super) fn new(wake: Wake) -> Self {
        Self {
            layers: VecDeque::new(),
            wake,
        }
    }

    /// A layer whose file `read` reads, on a thread, and gives what adds it
    pub(super) fn read(&mut self, read: impl FnOnce() -> Result<Add<B>, String> + Send + 'static) {
        let (sender, receiver) = channel();
        let wake = self.wake.clone();

        self.layers.push_back(receiver);
        std::thread::spawn(move || {
            // Nobody listens any more once the application quits
            let _ = sender.send(read());

            wake();
        });
    }

    /// A layer with nothing to read, added after those asked for before it
    pub(super) fn then(&mut self, add: impl FnOnce(&mut NativeMap<B>) -> Result<(), String> + Send + 'static) {
        let (sender, receiver) = channel();
        let add: Add<B> = Box::new(add);

        // The receiver is held here
        let _ = sender.send(Ok(add));

        self.layers.push_back(receiver);
    }

    /// Adds to `map` the layers read since, up to the first one still read: before each frame
    ///
    /// # Errors
    ///
    /// When a file could not be read, or its layer not made
    pub(super) fn add_read(&mut self, map: &mut NativeMap<B>) -> Result<(), String> {
        while let Some(layer) = self.layers.front() {
            let read = match layer.try_recv() {
                Ok(read) => read,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Err(STOPPED.to_owned()),
            };

            self.layers.pop_front();
            read?(map)?;
        }

        Ok(())
    }

    /// Adds all of them to `map`, waiting for their files: for a picture without a window
    ///
    /// # Errors
    ///
    /// As `add_read`
    pub(super) fn finish(self, map: &mut NativeMap<B>) -> Result<(), String> {
        self.layers
            .into_iter()
            .try_for_each(|layer| layer.recv().map_err(|_| STOPPED.to_owned())??(map))
    }
}

/// The thread reading a layer's file panicked, which it said itself
const STOPPED: &str = "a layer's file was not read: its thread stopped";

#[cfg(test)]
mod tests {
    use super::*;
    use isard_rhi::wgpu::frame::Wgpu;
    use std::sync::{Arc, Mutex};

    #[test]
    fn the_layers_are_added_in_their_order_without_waiting_for_a_file() {
        let mut map = match NativeMap::<Wgpu>::headless((64, 64), 1.0) {
            Ok(map) => map,
            Err(error) => return crate::app::adapter::no_adapter(&error),
        };
        let (woken, wakes) = channel();
        let woken = Mutex::new(woken);
        let mut opening = Opening::new(Arc::new(move || woken.lock().unwrap().send(()).unwrap()));
        let added = Arc::new(Mutex::new(Vec::new()));
        let adds = |name: &'static str| {
            let added = added.clone();

            move |_: &mut NativeMap<Wgpu>| {
                added.lock().unwrap().push(name);
                Ok(())
            }
        };
        let (answer, slow_server) = channel::<()>();
        let slow = adds("slow");

        opening.read(move || {
            slow_server.recv().map_err(|e| e.to_string())?;
            Ok(Box::new(slow))
        });
        opening.then(adds("ready"));

        // The window goes on without either: the second is over the first
        opening.add_read(&mut map).unwrap();
        assert!(added.lock().unwrap().is_empty());

        answer.send(()).unwrap();
        wakes.recv().unwrap();
        opening.add_read(&mut map).unwrap();
        assert_eq!(*added.lock().unwrap(), ["slow", "ready"]);

        opening.read(|| Err("no such file".to_owned()));
        assert_eq!(opening.finish(&mut map), Err("no such file".to_owned()));
    }
}
