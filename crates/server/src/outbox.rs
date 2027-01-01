//! What the world says to a connection, encoded as it's said and written out by the
//! connection's own thread.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use net::Down;

/// Bytes that may wait for one who reads slower than it's told things.
const MOST: usize = 8 << 20;

#[derive(Default)]
struct Waiting {
    frames: Vec<u8>,
    closed: bool,
}

#[derive(Default)]
struct Shared {
    waiting: Mutex<Waiting>,
    ready: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.waiting.lock().unwrap()
    }

    fn close(&self) {
        self.lock().closed = true;
        self.ready.notify_one();
    }
}

/// The world's end: closed once dropped.
pub struct Outbox {
    shared: Arc<Shared>,
    /// Something was said since the last flush.
    said: AtomicBool,
}

/// The writer's end.
pub struct Frames(Arc<Shared>);

pub fn outbox() -> (Outbox, Frames) {
    let shared = Arc::<Shared>::default();
    let outbox = Outbox {
        shared: shared.clone(),
        said: AtomicBool::default(),
    };
    (outbox, Frames(shared))
}

impl Outbox {
    pub fn tell(&self, msg: &Down) {
        self.add(|frames| net::append(frames, msg));
    }

    /// Closed if `what` can't be said: its client would no longer know how the world is.
    fn add(&self, what: impl FnOnce(&mut Vec<u8>) -> io::Result<()>) {
        self.said.store(true, Relaxed);
        let mut waiting = self.shared.lock();
        if !waiting.closed
            && let Err(e) = what(&mut waiting.frames)
        {
            store::log::error("message_too_long", e).send();
            waiting.closed = true;
        }
        if waiting.frames.len() > MOST {
            (waiting.frames, waiting.closed) = (Vec::new(), true);
        }
    }

    /// Has the writer send what was said since it last did.
    pub fn flush(&self) {
        if self.said.swap(false, Relaxed) {
            self.shared.ready.notify_one();
        }
    }
}

impl Drop for Outbox {
    fn drop(&mut self) {
        self.shared.close();
    }
}

/// Says `msg` to each of `to`, encoding it only once.
pub fn tell_all<'a>(to: impl IntoIterator<Item = &'a Outbox>, msg: &Down) {
    let mut frame = Vec::new();
    for outbox in to {
        outbox.add(|frames| {
            if frame.is_empty() {
                net::append(&mut frame, msg)?;
            }
            frames.extend_from_slice(&frame);
            Ok(())
        });
    }
}

impl Frames {
    /// Swaps `frames` for what waits to be written, once there's something; false when it's
    /// all written and no more will come.
    pub fn next(&self, frames: &mut Vec<u8>) -> bool {
        frames.clear();
        let waiting = self.0.lock();
        let idle = |w: &mut Waiting| w.frames.is_empty() && !w.closed;
        let mut waiting = self.0.ready.wait_while(waiting, idle).unwrap();
        std::mem::swap(frames, &mut waiting.frames);
        !frames.is_empty()
    }

    #[cfg(test)]
    pub fn now(&self) -> Vec<u8> {
        std::mem::take(&mut self.0.lock().frames)
    }
}

impl Drop for Frames {
    fn drop(&mut self) {
        self.0.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_that_never_reads_is_cut_off() {
        let (out, frames) = outbox();
        let line = Down::Refused("x".repeat(60_000));
        for _ in 0..=MOST / 60_000 {
            out.tell(&line);
        }
        out.tell(&line);
        assert!(!frames.next(&mut Vec::new()));
    }
}
