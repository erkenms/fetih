use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::sync::Arc;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::mpsc::{self, Receiver, Sender};

use crate::settings::Preferences;
use crate::speaker::{Clip, Player, Speaker};
use glam::IVec2;
use rodio::{Decoder, Source};
use tq::Vfs;

const CLICK: &str = "sound/btnclick.wav";
const TITLE_TRACK: &str = "sound/music.mp3";
/// Integrated loudness (EBU R 128) of music at full slider, 8 dB under the effects ceiling.
const MUSIC_LOUD: f32 = -23.0;
const FADE_S: f64 = 5.0;
/// How long a sound cut short takes to fall silent, so that it does not click.
const HUSH_MS: f64 = 60.0;
/// In LUFS over a sound's loudest 400 ms, as `loudness` has it: no effect is louder.
const LOUDEST: f32 = -15.0;
/// A sandstorm at its height, near the 90 of 255 that `CSandSys` plays it at on average.
pub const STORM: f32 = -29.0;
/// The wind an arrival comes in on: by itself, or under a voice of its own.
pub const GUST: f32 = LOUDEST;
pub const BREEZE: f32 = -22.0;

fn region_at(regions: &[data::MusicRegion], cell: IVec2) -> Option<usize> {
    regions.iter().position(|r| {
        r.areas.is_empty()
            || r.areas.iter().any(|&[min, max]| {
                cell.cmpge(IVec2::from(min)).all() && cell.cmple(IVec2::from(max)).all()
            })
    })
}

enum Track {
    Playing {
        start: f64,
        duration: f64,
        scale: f32,
        /// `None` while playing `intro`, `Some(i)` for `tracks[i]`.
        index: Option<usize>,
    },
    Waiting {
        until: f64,
        next: usize,
    },
}

/// Gain that brings a whole music piece to `MUSIC_LOUD` using its measured integrated LUFS
/// (EBU R 128), so every map and the title play at one level while soft openings stay soft.
fn music_scale(path: &str) -> f32 {
    let lufs = match path.to_ascii_lowercase().as_str() {
        "sound/music.mp3" => -12.6,
        "sound/weddingmarch.mp3" => -13.8,
        "sound/music03.mp3" => -14.8,
        "sound/land-loop.mp3" => -16.1,
        "sound/jianan.mp3" => -16.5,
        "sound/mountain.mp3" => -17.1,
        "sound/shore.mp3" => -17.3,
        "sound/deadorhealth.mp3" => -17.6,
        "sound/centralplains.mp3" => -18.1,
        "sound/snow.mp3" => -19.0,
        "sound/desert.mp3" => -19.7,
        "sound/bigmap.mp3" => -20.6,
        _ => -17.0,
    };
    gain_of(MUSIC_LOUD - lufs)
}

/// How loud a sound is where it's loudest in its first seconds, near a real meter's LUFS
/// (EBU R 128) played on two speakers, and how many tenths of a second in that is.
fn loudness(source: impl Source) -> (f32, u64) {
    let (channels, rate) = (source.channels().get().into(), source.sample_rate().get());
    // The ear hears little of the deep and more of the high.
    let ease = |hz: f32| 1. - (-std::f32::consts::TAU * hz / rate as f32).exp();
    let (deep, high) = (ease(60.), ease(1500.));
    let mut held = vec![[0.; 2]; channels];
    let tenth = rate as usize / 10 * channels;
    let mut tenths = [0f32; 50];
    for (i, mut s) in source.take(tenth * tenths.len()).enumerate() {
        let [low, mid] = &mut held[i % channels];
        *low += deep * (s - *low);
        s -= *low;
        *mid += high * (s - *mid);
        tenths[i / tenth] += (s + 0.6 * (s - *mid)).powi(2);
    }
    let sums = tenths.windows(4).map(|w| w.iter().sum::<f32>());
    let (most, at) =
        (sums.zip(0..)).fold((0., 0), |most, sum| if sum.0 > most.0 { sum } else { most });
    // Both speakers' power together; a single channel comes from both.
    let loud = 10. * (2. * most / (4 * tenth) as f32).max(1e-9).log10() - 0.6;
    (loud, at)
}

/// The same of a sound's file.
pub fn loudness_of(bytes: Arc<[u8]>) -> Option<(f32, u64)> {
    Some(loudness(Decoder::new(Cursor::new(bytes)).ok()?))
}

pub fn gain_of(decibels: f32) -> f32 {
    10f32.powf(decibels / 20.)
}

/// A sound's file, and its `loudness`.
type Sample = (Arc<[u8]>, (f32, u64));

enum AudioJob {
    Sample {
        key: String,
        path: String,
    },
    Track {
        epoch: u64,
        path: String,
        duration: f64,
        index: Option<usize>,
        start: f64,
    },
}

enum AudioDone {
    Sample {
        key: String,
        sample: Option<Sample>,
    },
    Track {
        epoch: u64,
        path: String,
        bytes: Option<Arc<[u8]>>,
        duration: f64,
        index: Option<usize>,
        start: f64,
    },
}

/// Reads sounds beside the game.
#[cfg(not(target_arch = "wasm32"))]
struct Loader(Sender<AudioJob>, Receiver<AudioDone>);

#[cfg(not(target_arch = "wasm32"))]
impl Loader {
    fn new(vfs: &Arc<Vfs>) -> Self {
        let (job_tx, job_rx) = mpsc::channel::<AudioJob>();
        let (done_tx, done_rx) = mpsc::channel::<AudioDone>();
        let vfs = Arc::clone(vfs);
        std::thread::spawn(move || {
            while let Ok(job) = job_rx.recv() {
                let done = match job {
                    AudioJob::Sample { key, path } => {
                        let sample = vfs.read(&path).and_then(|raw| {
                            let bytes: Arc<[u8]> = raw.into();
                            let loud = loudness_of(bytes.clone())?;
                            Some((bytes, loud))
                        });
                        AudioDone::Sample { key, sample }
                    }
                    AudioJob::Track {
                        epoch,
                        path,
                        duration,
                        index,
                        start,
                    } => {
                        let bytes = vfs.read(&path).map(Arc::<[u8]>::from);
                        AudioDone::Track {
                            epoch,
                            path,
                            bytes,
                            duration,
                            index,
                            start,
                        }
                    }
                };
                if done_tx.send(done).is_err() {
                    break;
                }
            }
        });
        Self(job_tx, done_rx)
    }

    fn ask(&mut self, job: AudioJob) {
        let _ = self.0.send(job);
    }

    fn done(&mut self) -> Vec<AudioDone> {
        self.1.try_iter().collect()
    }
}

/// In a browser the page reads them, and another worker listens how loud they are.
#[cfg(target_arch = "wasm32")]
#[derive(Default)]
struct Loader {
    samples: Vec<(String, std::sync::mpsc::Receiver<crate::browser::Help>)>,
    tracks: Vec<AudioDone>,
}

#[cfg(target_arch = "wasm32")]
impl Loader {
    fn new(_: &Arc<Vfs>) -> Self {
        Self::default()
    }

    fn ask(&mut self, job: AudioJob) {
        match job {
            AudioJob::Sample { key, path } => {
                let answer = crate::browser::ask_help("loudness", &path);
                self.samples.push((key, answer));
            }
            AudioJob::Track {
                epoch,
                path,
                duration,
                index,
                start,
            } => self.tracks.push(AudioDone::Track {
                epoch,
                path,
                bytes: Some(Arc::default()),
                duration,
                index,
                start,
            }),
        }
    }

    fn done(&mut self) -> Vec<AudioDone> {
        let mut done = std::mem::take(&mut self.tracks);
        self.samples.retain(|(key, answer)| {
            let Ok(help) = answer.try_recv() else {
                return true;
            };
            let [loud, at] = help.numbers;
            let key = key.clone();
            // None is so loud: there is no such sound.
            let sample = (loud != f32::INFINITY).then(|| (Arc::default(), (loud, at as u64)));
            done.push(AudioDone::Sample { key, sample });
            false
        });
        done
    }
}

struct QueuedEffect {
    path: String,
    gain: f32,
    share: f32,
    speed: f32,
    delay_ms: u64,
}

pub struct Sound {
    sink: Option<Speaker>,
    actions: HashMap<(u32, u32, u32), String>,
    cache: HashMap<String, Option<Sample>>,
    loader: Option<Loader>,
    pending_samples: HashSet<String>,
    queued_effects: HashMap<String, Vec<QueuedEffect>>,
    music_gen: u64,
    regions: &'static [data::MusicRegion],
    music: Option<Player>,
    /// Another window is in front.
    away: bool,
    music_gain: f32,
    effects_gain: f32,
    /// The effects heard: the file, whether another hero's, and since when it is hushed.
    playing: Vec<(String, bool, Option<f64>, Player)>,
    /// The wind blowing, and its file.
    wind: Option<(&'static str, Player)>,
    region: Option<usize>,
    track: Option<Track>,
    impacts: HashMap<String, [f64; 2]>,
    variation: crate::monster::Rng,
}

impl Sound {
    pub fn load(vfs: &Arc<Vfs>, map: net::MapId, headless: bool) -> Self {
        let sink = (!headless).then(Speaker::open).flatten();
        let actions = (vfs.read("ini/ActionSound.ini").filter(|_| sink.is_some()))
            .map(|d| parse_actions(&d))
            .unwrap_or_default();
        let loader = sink.is_some().then(|| Loader::new(vfs));
        Self {
            sink,
            actions,
            cache: HashMap::new(),
            loader,
            pending_samples: HashSet::new(),
            queued_effects: HashMap::new(),
            music_gen: 0,
            regions: &map.get().music,
            music: None,
            away: false,
            music_gain: 1.,
            effects_gain: 1.,
            playing: Vec::new(),
            wind: None,
            region: None,
            track: None,
            impacts: HashMap::new(),
            variation: crate::monster::Rng(71),
        }
    }

    /// The hero creation screens': `music.mp3` looped.
    pub fn title(vfs: &Arc<Vfs>) -> Self {
        let mut sound = Self::load(vfs, data::get().home().map, false);
        sound.levels(&Preferences::load());
        sound.music = sound.looped(
            vfs,
            TITLE_TRACK,
            music_scale(TITLE_TRACK) * sound.music_gain,
        );
        sound
    }

    fn player(&self, clip: Clip, volume: f32) -> Option<Player> {
        self.sink.as_ref()?.play(clip, volume)
    }

    fn looped(&self, vfs: &Vfs, path: &str, volume: f32) -> Option<Player> {
        self.sink.as_ref()?;
        let bytes = if cfg!(target_arch = "wasm32") {
            Arc::default()
        } else {
            vfs.read(path)?.into()
        };
        let looped = true;
        let clip = Clip::new(path, bytes);
        self.player(Clip { looped, ..clip }, volume)
    }

    pub fn levels(&mut self, prefs: &Preferences) {
        let on = f32::from(u8::from(prefs.background || !self.away));
        self.music_gain = on * f32::from(prefs.music) / 100.;
        self.effects_gain = on * f32::from(prefs.effects) / 100.;
        for (.., player) in &self.playing {
            player.set_volume(self.effects_gain);
        }
        if self.effects_gain == 0.0
            && let Some((_, player)) = &self.wind
        {
            player.set_volume(0.0);
        }
        // The title's; an area's goes by `update` (mute immediately if silenced while away).
        if let Some(player) = &self.music {
            match self.track {
                None => player.set_volume(music_scale(TITLE_TRACK) * self.music_gain),
                Some(_) if self.music_gain == 0.0 => player.set_volume(0.0),
                _ => {}
            }
        }
    }

    /// Whether another window is in front of the game's.
    pub fn set_away(&mut self, away: bool, prefs: &Preferences) {
        self.away = away;
        self.levels(prefs);
    }

    pub fn set_map(&mut self, map: net::MapId) {
        self.regions = &map.get().music;
        self.music_gen = self.music_gen.wrapping_add(1);
        self.music = None;
        self.region = None;
        self.track = None;
    }

    fn drain_loaded(&mut self) {
        let ready = self.loader.as_mut().map(Loader::done).unwrap_or_default();
        for done in ready {
            match done {
                AudioDone::Sample { key, sample } => {
                    self.pending_samples.remove(&key);
                    self.cache.insert(key.clone(), sample.clone());
                    if let Some(queued) = self.queued_effects.remove(&key)
                        && let Some(sample) = sample
                    {
                        for q in queued {
                            self.play_sample(
                                &q.path, &sample, q.gain, q.share, q.speed, q.delay_ms,
                            );
                        }
                    }
                }
                AudioDone::Track {
                    epoch,
                    path,
                    bytes,
                    duration,
                    index,
                    start,
                } => {
                    if epoch != self.music_gen {
                        continue;
                    }
                    let Some(bytes) = bytes else { continue };
                    let Some(player) = self.player(Clip::new(&path, bytes), 0.0) else {
                        continue;
                    };
                    self.music = Some(player);
                    self.track = Some(Track::Playing {
                        start,
                        duration,
                        scale: music_scale(&path),
                        index,
                    });
                }
            }
        }
    }

    fn request_sample(&mut self, key: String, path: &str) {
        if self.pending_samples.insert(key.clone())
            && let Some(loader) = &mut self.loader
        {
            loader.ask(AudioJob::Sample {
                key,
                path: path.to_owned(),
            });
        }
    }

    fn cached_sample(&mut self, path: &str) -> Option<Sample> {
        self.drain_loaded();
        if !path.bytes().any(|b| b.is_ascii_uppercase()) {
            if let Some(entry) = self.cache.get(path) {
                return entry.clone();
            }
            self.request_sample(path.to_owned(), path);
            return None;
        }
        let key = path.to_ascii_lowercase();
        if let Some(entry) = self.cache.get(&key) {
            return entry.clone();
        }
        self.request_sample(key, path);
        None
    }

    /// Loops the wind in `path` as hard as it blows, 0 to 1, `height` loud at 1. The recordings
    /// begin softly, so it comes in just before their loudest part.
    pub fn wind(&mut self, _vfs: &Vfs, path: &'static str, height: f32, strength: f32) {
        if strength <= 0.0 || self.sink.is_none() {
            self.wind = None;
            return;
        }
        let Some((bytes, (loud, at))) = self.cached_sample(path) else {
            return;
        };
        let volume = self.effects_gain * strength * gain_of(height - loud);
        if let Some((playing, player)) = &self.wind
            && *playing == path
        {
            player.set_volume(volume);
        } else {
            let clip = Clip {
                looped: true,
                skip: (at * 100).saturating_sub(300),
                ..Clip::new(path, bytes)
            };
            self.wind = self.player(clip, volume).map(|p| (path, p));
        }
    }

    /// Plays a one-shot sound effect from the client's sound folder.
    pub fn play(&mut self, vfs: &Vfs, path: &str) {
        self.effect(vfs, path, Self::gain(path), 1., 1., 0);
    }

    fn gain(path: &str) -> f32 {
        // The buff and blade effects each last over two seconds, spanning several swings.
        match path {
            "sound/magic002.wav" => 0.24,
            "sound/thunder.wav" => 0.33,
            "sound/fire.wav" | "sound/Health.wav" | "sound/thunder05.wav" => 0.5,
            "sound/bow.wav" => 0.42,
            "sound/bow1.wav" | "sound/bow2.wav" => 0.32,
            "sound/KOflash.wav" => 0.28,
            "sound/magic018.wav" => 0.45,
            "sound/magic029.wav" | "sound/magic030.wav" => 0.32,
            _ => 1.,
        }
    }

    /// The ms of silence some begin with, too long for what they are played at.
    fn silence(path: &str) -> u64 {
        match path {
            "sound/ninjamagic-03bout.wav" => 120,
            crate::skill::STEP_BACK_SOUND => 165,
            _ => 0,
        }
    }

    fn play_sample(
        &mut self,
        path: &str,
        (bytes, (loud, _)): &Sample,
        gain: f32,
        share: f32,
        speed: f32,
        delay_ms: u64,
    ) {
        let gain = gain.min(gain_of(LOUDEST - *loud)) * share;
        self.playing.retain(|(.., player)| !player.empty());
        let clip = Clip {
            skip: Self::silence(path),
            delay: delay_ms,
            speed,
            gain,
            ..Clip::new(path, bytes.clone())
        };
        let player = self.player(clip, self.effects_gain);
        (self.playing).extend(player.map(|p| (path.to_owned(), share < 1.0, None, p)));
    }

    /// `share` is how much of it is heard from where it plays.
    fn effect(&mut self, _vfs: &Vfs, path: &str, gain: f32, share: f32, speed: f32, delay_ms: u64) {
        if self.sink.is_none() {
            return;
        }
        self.drain_loaded();
        let entry = if !path.bytes().any(|b| b.is_ascii_uppercase()) {
            self.cache.get(path).cloned()
        } else {
            self.cache.get(&path.to_ascii_lowercase()).cloned()
        };
        match entry {
            Some(Some(sample)) => {
                self.play_sample(path, &sample, gain, share, speed, delay_ms);
            }
            Some(None) => {}
            None => {
                let key = path.to_ascii_lowercase();
                self.request_sample(key.clone(), path);
                let q = self.queued_effects.entry(key).or_default();
                if q.len() < 4 {
                    q.push(QueuedEffect {
                        path: path.to_owned(),
                        gain,
                        share,
                        speed,
                        delay_ms,
                    });
                }
            }
        }
    }

    /// The cry a monster of `look` dies with, once for all that die together.
    pub fn monster_death(&mut self, vfs: &Vfs, look: u32, now: f64) {
        if let Some(path) = action_sound(&self.actions, look, 999, 330).map(str::to_owned) {
            self.impact(vfs, &path, now);
        }
    }

    // A fan releases together but its arrows arrive over several frames.
    pub fn impact(&mut self, vfs: &Vfs, path: &str, now: f64) {
        self.spell(vfs, path, now, false);
    }

    pub fn spell(&mut self, vfs: &Vfs, path: &str, now: f64, remote: bool) {
        if path.is_empty() || self.sink.is_none() {
            return;
        }
        // A nearby cast must never suppress our own cue for the same spell.
        let times = if let Some(times) = self.impacts.get_mut(path) {
            times
        } else {
            self.impacts
                .entry(path.to_owned())
                .or_insert([f64::NEG_INFINITY; 2])
        };
        let last = &mut times[usize::from(remote)];
        let arrow = matches!(path, "sound/bow1.wav" | "sound/bow2.wav");
        if *last == now || ((remote || arrow) && now - *last < 90.) {
            return;
        }
        let volley = arrow && now - *last < 380.;
        *last = now;
        let gain = Self::gain(path);
        let share = if remote { 0.24 } else { 1. };
        if volley {
            let speed = self.variation.range(92, 108) as f32 / 100.;
            self.effect(vfs, path, gain, share * 0.4, speed, 0);
        } else {
            self.effect(vfs, path, gain, share, 1., 0);
        }
    }

    pub fn click(&mut self, vfs: &Vfs) {
        self.play(vfs, CLICK);
    }

    pub fn drop_item(&mut self, vfs: &Vfs, id: u32) {
        let path = match id / 1000 {
            400..=699 | 350..=389 => "sound/dropequip.wav",
            111..=139 | 150..=160 | 900 => "sound/dropequip1.wav",
            1000..=1019 => "sound/DropMedicine.wav",
            1030..=1039 => "sound/DropBook.wav",
            _ => "sound/DropItem.wav",
        };
        self.play(vfs, path);
    }

    /// The sound of a hero's three blows, the first of which lands in `hit` ms.
    pub fn triple(&mut self, vfs: &Vfs, path: &str, hit: f64, remote: bool) {
        // How far into each its first blow is.
        let first = match path.to_ascii_lowercase().ends_with("threehit.wav") {
            true => 45.0,
            false => 10.0,
        };
        self.later(vfs, path, (hit - first).max(0.0), remote);
    }

    /// Plays it in `ms`.
    pub fn later(&mut self, vfs: &Vfs, path: &str, ms: f64, remote: bool) {
        let share = if remote { 0.24 } else { 1. };
        self.effect(vfs, path, Self::gain(path), share, 1., ms as u64);
    }

    /// Cuts short at `at` what plays or waits to play of `path`, the hero's own or a `remote` one's.
    pub fn hush(&mut self, path: &str, remote: bool, at: f64) {
        for (playing, far, hushed, _) in &mut self.playing {
            if *far == remote && playing.eq_ignore_ascii_case(path) {
                hushed.get_or_insert(at);
            }
        }
        if let Some(queued) = self.queued_effects.get_mut(&path.to_ascii_lowercase()) {
            queued.retain(|q| (q.share < 1.0) != remote);
        }
    }

    /// The same for what `action` sounded.
    pub fn hush_action(&mut self, body: u32, stance: u32, action: u32, at: f64) {
        if let Some(path) = action_sound(&self.actions, body, stance, action).map(str::to_owned) {
            self.hush(&path, false, at);
        }
    }

    /// Looks up `<body|look>.<weapon/1000|999>.<action>` in `ActionSound.ini`.
    pub fn action(&mut self, vfs: &Vfs, body: u32, stance: u32, action: u32) {
        if let Some(path) = action_sound(&self.actions, body, stance, action).map(str::to_owned) {
            let gain = if matches!(action, 130 | 131) {
                0.42
            } else {
                1.
            };
            // A weapon's swing is heard all day: never twice quite the same.
            let speed = match action {
                401..=409 => self.variation.range(97, 103) as f32 / 100.,
                _ => 1.,
            };
            self.effect(vfs, &path, gain, 1., speed, 0);
        }
    }

    /// Updates area background music from `maps.toml` (`now` in ms).
    pub fn update(&mut self, vfs: &Vfs, cell: IVec2, now: f64) {
        if self.sink.is_none() {
            return;
        }
        self.drain_loaded();
        let gain = self.effects_gain;
        self.playing.retain(|(_, _, hushed, player)| {
            let left = hushed.map_or(1.0, |since| 1.0 - (now - since) / HUSH_MS);
            if hushed.is_some() {
                player.set_volume(gain * left.clamp(0.0, 1.0) as f32);
            }
            left > 0.0
        });
        if self.regions.is_empty() {
            return;
        }
        let now_s = now / 1000.0;
        if let Some(next) = region_at(self.regions, cell)
            && self.region != Some(next)
        {
            self.region = Some(next);
            let first = self.regions[next].intro.is_none().then_some(0);
            self.start_track(vfs, next, first, now_s);
            return;
        }
        let Some(ri) = self.region else { return };
        match self.track {
            Some(Track::Playing {
                start,
                duration,
                scale,
                index,
            }) => {
                let elapsed = (now_s - start).max(0.0);
                let finished = elapsed >= duration || self.music.as_ref().is_none_or(Player::empty);
                if finished {
                    self.music = None;
                    let len = self.regions[ri].tracks.len();
                    self.track = Some(Track::Waiting {
                        until: now_s + f64::from(self.regions[ri].delay),
                        next: index.map_or(0, |i| (i + 1) % len),
                    });
                } else if let Some(player) = &self.music {
                    let fade_in = (elapsed / FADE_S).clamp(0.0, 1.0);
                    let fade_out = ((duration - elapsed) / FADE_S).clamp(0.0, 1.0);
                    player.set_volume(self.music_gain * scale * fade_in.min(fade_out) as f32);
                }
            }
            Some(Track::Waiting { until, next }) if now_s >= until => {
                self.start_track(vfs, ri, Some(next), now_s);
            }
            _ => {}
        }
    }

    fn start_track(&mut self, vfs: &Vfs, region: usize, index: Option<usize>, now_s: f64) {
        let r = &self.regions[region];
        let entry = match index {
            None => r.intro.as_ref(),
            Some(i) => r.tracks.get(i),
        };
        self.music = None;
        self.track = None;
        if let Some(song) = entry {
            let path = format!("sound/{}.mp3", song.track);
            self.play_track(vfs, &path, f64::from(song.duration), index, now_s);
        }
    }

    /// The wedding march in place of the area's music, for its first minute (`now` in ms).
    pub fn wedding(&mut self, vfs: &Vfs, now: f64) {
        self.play_track(vfs, "sound/WeddingMarch.mp3", 60.0, None, now / 1000.0);
    }

    fn play_track(
        &mut self,
        _vfs: &Vfs,
        path: &str,
        duration: f64,
        index: Option<usize>,
        start: f64,
    ) {
        if self.sink.is_none() {
            return;
        }
        self.music_gen = self.music_gen.wrapping_add(1);
        self.music = None;
        self.track = None;
        if let Some(loader) = &mut self.loader {
            loader.ask(AudioJob::Track {
                epoch: self.music_gen,
                path: path.to_owned(),
                duration,
                index,
                start,
            });
        }
    }
}

fn action_sound(
    actions: &HashMap<(u32, u32, u32), String>,
    body: u32,
    stance: u32,
    action: u32,
) -> Option<&str> {
    // ActionSound.ini omits Ninja Scythe (511) and solo Katana (601) and has a pair of Katanas
    // (672) thud like clubs, so they cut like the Ninja's epic pair (679). Most stances only
    // list 401..=403 even though attacks cycle through 404.
    let stance = match stance {
        601 | 672 => 679,
        rules::gear::PISTOL_STANCE if action >= rules::gear::PISTOL_BLOWS => 675,
        _ => stance,
    };
    let fallback_stance = if stance == 511 { 510 } else { stance };
    let fallback_action = match action {
        404..=409 => 401 + (action - 401) % 3,
        _ => action,
    };
    [
        (stance, action),
        (stance, fallback_action),
        (fallback_stance, action),
        (fallback_stance, fallback_action),
        (999, action),
    ]
    .into_iter()
    .find_map(|(s, a)| actions.get(&(body, s, a)).map(String::as_str))
}

/// The newer weapons are listed twice, the second time with their own sounds.
fn parse_actions(data: &[u8]) -> HashMap<(u32, u32, u32), String> {
    let mut actions = HashMap::new();
    tq::ini_visit(data, |section, key, sound| {
        let mut ids = key.split('.').map(|id| id.parse().ok());
        if section.is_empty()
            && !sound.is_empty()
            && !sound.eq_ignore_ascii_case("none")
            && let (Some(Some(body)), Some(Some(stance)), Some(Some(action))) =
                (ids.next(), ids.next(), ids.next())
        {
            actions.insert((body, stance, action), sound.to_string());
        }
    });
    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn music_follows_map_and_cell() {
        let regions = |key| &net::MapId::by_key(key).unwrap().get().music;
        let twin = regions("twin_city");
        let city = region_at(twin, IVec2::new(300, 278)).unwrap();
        let town = &twin[city];
        let intro = town.intro.as_ref().unwrap();
        assert_eq!((intro.track.as_str(), intro.duration), ("music03", 30));
        assert_eq!(town.delay, 5);
        assert_eq!(town.tracks[0].track, "Centralplains");
        assert_eq!(town.tracks[0].duration, 67);
        for (x, y) in [(310, 332), (310, 298), (310, 277), (379, 255)] {
            assert_eq!(region_at(twin, IVec2::new(x, y)), Some(city));
        }
        for (x, y) in [(310, 333), (380, 255), (400, 300)] {
            let shore = region_at(twin, IVec2::new(x, y)).unwrap();
            assert_eq!(twin[shore].tracks[0].track, "Shore");
        }
        let market = regions("market");
        let street = &market[region_at(market, IVec2::new(200, 200)).unwrap()];
        assert!(street.intro.is_none());
        assert_eq!(street.tracks[0].track, "Jianan");
        let cave = regions("tiger_cave");
        assert_eq!(
            cave[region_at(cave, IVec2::new(50, 50)).unwrap()].tracks[0].track,
            "DeadorHealth"
        );
    }

    #[test]
    fn client_sounds_parse_and_decode() {
        let root = tq::pack_dir();
        if !root.exists() {
            return;
        }
        let vfs = Vfs::pack(&root).unwrap();
        let actions = parse_actions(&vfs.read("ini/ActionSound.ini").unwrap());
        for (key, expected) in [
            ((3, 999, 110), "sound/walk.wav"),
            ((3, 999, 120), "sound/runL.wav"),
            ((3, 999, 121), "sound/runR.wav"),
            ((3, 999, 130), "sound/jump.wav"),
            ((1, 999, 330), "sound/faint01.wav"),
            ((2, 999, 330), "sound/faint02.wav"),
            ((3, 999, 330), "sound/faint03.wav"),
            ((4, 999, 330), "sound/faint04.wav"),
        ] {
            assert_eq!(actions.get(&key).map(String::as_str), Some(expected));
        }

        for path in [
            CLICK,
            "sound/DropItem.wav",
            "sound/DropMedicine.wav",
            "sound/DropBook.wav",
            "sound/dropequip.wav",
            "sound/dropequip1.wav",
            "sound/walk.wav",
            "sound/runL.wav",
            "sound/runR.wav",
            "sound/jump.wav",
            "sound/faint01.wav",
            "sound/faint02.wav",
            "sound/faint03.wav",
            "sound/faint04.wav",
        ]
        .into_iter()
        .map(String::from)
        .chain(
            data::get()
                .maps()
                .flat_map(|(_, map)| &map.music)
                .flat_map(|r| r.intro.iter().chain(&r.tracks))
                .map(|song| format!("sound/{}.mp3", song.track))
                .collect::<std::collections::BTreeSet<_>>(),
        ) {
            let bytes = vfs.read(&path).unwrap_or_else(|| panic!("missing {path}"));
            let mut dec =
                Decoder::new(Cursor::new(bytes)).unwrap_or_else(|e| panic!("decode {path}: {e}"));
            assert!(dec.next().is_some(), "empty decode for {path}");
        }
    }

    #[test]
    fn every_weapon_stance_has_decodable_attack_sounds() {
        let root = tq::pack_dir();
        if !root.exists() {
            return;
        }
        let vfs = Vfs::pack(&root).unwrap();
        let actions = parse_actions(&vfs.read("ini/ActionSound.ini").unwrap());

        let mut kinds: Vec<u32> = data::get()
            .all_items()
            .filter_map(|item| {
                let k = item.id / 1000;
                (400..=699).contains(&k).then_some(k)
            })
            .collect();
        kinds.sort_unstable();
        kinds.dedup();

        let mut stances = std::collections::BTreeSet::new();
        let look_stance = |right: Option<u32>, left: Option<u32>| {
            let mut inv = rules::gear::Inventory::default();
            inv.worn[rules::gear::Gear::Right as usize] =
                right.map(|id| rules::gear::Stack::new(id, 1));
            inv.worn[rules::gear::Gear::Left as usize] =
                left.map(|id| rules::gear::Stack::new(id, 1));
            rules::hero::look(&inv, 3, 0).stance
        };
        stances.insert(look_stance(None, None));
        stances.insert(look_stance(None, Some(900_000)));
        for &k in &kinds {
            let id = k * 1000;
            stances.insert(look_stance(Some(id), None));
            if !rules::gear::is_two_handed(id) && !rules::gear::is_bow(id) {
                stances.insert(look_stance(Some(id), Some(900_000)));
            }
            for &l in &kinds {
                if rules::gear::Gear::dual_stance(id, l * 1000).is_some() {
                    stances.insert(look_stance(Some(id), Some(l * 1000)));
                }
            }
        }

        assert_eq!(
            action_sound(&actions, 3, 511, 401),
            Some("sound/lgun_m01.wav")
        );
        assert_eq!(
            action_sound(&actions, 3, 601, 401),
            Some("sound/ninja401_accack.wav")
        );
        assert_eq!(
            action_sound(&actions, 3, 420, 404),
            Some("sound/sword_m01.wav")
        );

        let mut decoded = std::collections::HashSet::new();
        for stance in stances {
            let range = if matches!(stance, 610 | 673) {
                401..=409
            } else {
                401..=404
            };
            for act in range {
                let path = action_sound(&actions, 3, stance, act).unwrap_or_else(|| {
                    panic!("missing attack sound for stance {stance} action {act}")
                });
                if decoded.insert(path.to_owned()) {
                    let bytes = vfs.read(path).unwrap_or_else(|| {
                        panic!("missing file {path} for stance {stance} action {act}")
                    });
                    let mut dec = Decoder::new(Cursor::new(bytes))
                        .unwrap_or_else(|e| panic!("decode {path}: {e}"));
                    assert!(dec.next().is_some(), "empty decode for {path}");
                }
            }
        }
    }
}
