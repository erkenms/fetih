//! What sounds come out of: the computer's speakers, or the page the game runs on.
use std::sync::Arc;

/// A sound to play.
pub struct Clip<'a> {
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub path: &'a str,
    /// Its file; none in a browser, whose page fetches it by its path.
    pub bytes: Arc<[u8]>,
    pub looped: bool,
    /// Ms of its beginning left out, and ms before it is heard.
    pub skip: u64,
    pub delay: u64,
    pub speed: f32,
    /// How loud it is of itself, under its player's volume.
    pub gain: f32,
}

impl<'a> Clip<'a> {
    pub fn new(path: &'a str, bytes: Arc<[u8]>) -> Self {
        Self {
            path,
            bytes,
            looped: false,
            skip: 0,
            delay: 0,
            speed: 1.0,
            gain: 1.0,
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod place {
    use std::io::Cursor;
    use std::time::Duration;

    use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Source};

    use super::Clip;

    pub struct Speaker(MixerDeviceSink);

    impl Speaker {
        pub fn open() -> Option<Self> {
            let mut sink = DeviceSinkBuilder::open_default_sink().ok()?;
            sink.log_on_drop(false);
            Some(Self(sink))
        }

        pub fn play(&self, clip: Clip, volume: f32) -> Option<Player> {
            let (skip, delay) = (
                Duration::from_millis(clip.skip),
                Duration::from_millis(clip.delay),
            );
            let file = Cursor::new(clip.bytes);
            let player = rodio::Player::connect_new(self.0.mixer());
            player.set_volume(volume);
            if clip.looped {
                player.append(Decoder::new_looped(file).ok()?.skip_duration(skip));
            } else {
                let source = Decoder::new(file).ok()?.skip_duration(skip);
                let source = source.speed(clip.speed).amplify(clip.gain);
                player.append(source.delay(delay));
            }
            Some(Player(player))
        }
    }

    /// A sound that plays, until dropped.
    pub struct Player(rodio::Player);

    impl Player {
        pub fn set_volume(&self, volume: f32) {
            self.0.set_volume(volume);
        }

        pub fn empty(&self) -> bool {
            self.0.empty()
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod place {
    use std::cell::Cell;
    use std::collections::HashSet;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

    use super::Clip;
    use crate::browser::{play, stop, volume};

    static MADE: AtomicU32 = AtomicU32::new(0);
    /// Those that came to their end.
    static ENDED: Mutex<Option<HashSet<u32>>> = Mutex::new(None);

    pub fn ended(id: u32) {
        ENDED
            .lock()
            .unwrap()
            .get_or_insert_with(HashSet::new)
            .insert(id);
    }

    pub struct Speaker;

    impl Speaker {
        pub fn open() -> Option<Self> {
            Some(Self)
        }

        pub fn play(&self, clip: Clip, loud: f32) -> Option<Player> {
            let id = MADE.fetch_add(1, Relaxed);
            let (skip, delay) = (clip.skip as f64, clip.delay as f64);
            let path = clip.path.to_ascii_lowercase();
            play(
                id,
                &path,
                clip.looped,
                skip,
                delay,
                clip.speed,
                clip.gain,
                loud,
            );
            Some(Player {
                id,
                loud: Cell::new(loud),
            })
        }
    }

    pub struct Player {
        id: u32,
        loud: Cell<f32>,
    }

    impl Player {
        pub fn set_volume(&self, loud: f32) {
            if self.loud.replace(loud) != loud {
                volume(self.id, loud);
            }
        }

        pub fn empty(&self) -> bool {
            let ended = ENDED.lock().unwrap();
            ended.as_ref().is_some_and(|all| all.contains(&self.id))
        }
    }

    impl Drop for Player {
        fn drop(&mut self) {
            let mut ended = ENDED.lock().unwrap();
            if !ended.as_mut().is_some_and(|all| all.remove(&self.id)) {
                stop(self.id);
            }
        }
    }
}

pub use place::*;
