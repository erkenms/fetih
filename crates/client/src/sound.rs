use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;

use crate::settings::Preferences;
use glam::IVec2;
use rodio::buffer::SamplesBuffer;
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source};
use tq::Vfs;

const CLICK: &str = "sound/btnclick.wav";
const TITLE_TRACK: &str = "sound/music.mp3";
/// Integrated loudness (EBU R 128) of music at full slider, 8 dB under the effects ceiling.
const MUSIC_LOUD: f32 = -23.0;
const FADE_S: f64 = 5.0;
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

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Strike {
    Melee,
    Arrow,
    Magic,
}

impl Strike {
    fn resonance(self, critical: bool) -> SamplesBuffer {
        use std::f32::consts::TAU;
        // A short falling thump under the recording, then the material ringing out.
        let (base, modes, decay) = match self {
            Self::Melee => (97., [847., 2120., 3372.], 23.),
            Self::Arrow => (128., [362., 604., 1455.], 47.),
            Self::Magic => (79., [634., 1528., 2271.], 16.),
        };
        let mut samples = Vec::new();
        let rate = 24000;
        for i in 0..if critical { rate * 3 / 4 } else { rate / 3 } {
            let t = i as f32 / rate as f32;
            let phase = TAU * (base * t + 1.6 * (1. - (-85. * t).exp()));
            let body = (phase.sin() + 0.32 * (phase * 2.05).sin()) * (-32. * t).exp();
            let ring = |hz: f32| (TAU * hz * t).sin();
            let edge = ring(modes[0]) + 0.6 * ring(modes[1]) + 0.32 * ring(modes[2]);
            let dry = 0.19 * body + 0.049 * edge * (-decay * t).exp();
            for side in [-1., 1.] {
                let mut sample = dry;
                if critical {
                    let u = (t - 0.037).max(0.);
                    let glint = (TAU * (1601. + side * 2.) * u).sin()
                        + 0.5 * (TAU * (2579. - side * 4.) * u).sin()
                        + 0.28 * (TAU * 4133. * u).sin();
                    sample = 1.22 * dry + 0.091 * glint * (-8. * u).exp();
                }
                samples.push(sample);
            }
        }
        SamplesBuffer::new(2.try_into().unwrap(), rate.try_into().unwrap(), samples)
    }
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

pub fn gain_of(decibels: f32) -> f32 {
    10f32.powf(decibels / 20.)
}

/// A sound's file, and its `loudness`.
type Sample = (Arc<[u8]>, (f32, u64));

pub struct Sound {
    sink: Option<MixerDeviceSink>,
    actions: HashMap<(u32, u32, u32), String>,
    cache: HashMap<String, Option<Sample>>,
    regions: &'static [data::MusicRegion],
    music: Option<Player>,
    /// Another window is in front.
    away: bool,
    music_gain: f32,
    effects_gain: f32,
    playing: Vec<Player>,
    /// The wind blowing, and its file.
    wind: Option<(&'static str, Player)>,
    region: Option<usize>,
    track: Option<Track>,
    impacts: HashMap<String, [f64; 2]>,
    resonances: HashMap<(Strike, bool), SamplesBuffer>,
    last_voice: f64,
    last_cut: u32,
    next_hit: f64,
    next_critical: f64,
    last_death: f64,
    variation: crate::monster::Rng,
}

impl Sound {
    pub fn load(vfs: &Vfs, map: net::MapId, headless: bool) -> Self {
        let sink = (!headless)
            .then(|| DeviceSinkBuilder::open_default_sink().ok())
            .flatten()
            .map(|mut sink| {
                sink.log_on_drop(false);
                sink
            });
        let actions = (vfs.read("ini/ActionSound.ini").filter(|_| sink.is_some()))
            .map(|d| parse_actions(&d))
            .unwrap_or_default();
        Self {
            sink,
            actions,
            cache: HashMap::new(),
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
            next_critical: 0.,
            resonances: HashMap::new(),
            last_voice: f64::NEG_INFINITY,
            last_cut: 0,
            next_hit: 0.,
            last_death: f64::NEG_INFINITY,
            variation: crate::monster::Rng(71),
        }
    }

    /// The hero creation screens': `music.mp3` looped.
    pub fn title(vfs: &Vfs) -> Self {
        let mut sound = Self::load(vfs, data::get().home().map, false);
        sound.levels(&Preferences::load());
        sound.music = sound.looped(
            vfs,
            TITLE_TRACK,
            music_scale(TITLE_TRACK) * sound.music_gain,
        );
        sound
    }

    fn player(&self, source: impl rodio::Source + Send + 'static, volume: f32) -> Option<Player> {
        let player = Player::connect_new(self.sink.as_ref()?.mixer());
        player.set_volume(volume);
        player.append(source);
        Some(player)
    }

    fn looped(&self, vfs: &Vfs, path: &str, volume: f32) -> Option<Player> {
        self.sink.as_ref()?;
        let source = Decoder::new_looped(Cursor::new(vfs.read(path)?)).ok()?;
        self.player(source, volume)
    }

    pub fn levels(&mut self, prefs: &Preferences) {
        let on = f32::from(u8::from(prefs.background || !self.away));
        self.music_gain = on * f32::from(prefs.music) / 100.;
        self.effects_gain = on * f32::from(prefs.effects) / 100.;
        for player in &self.playing {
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
        self.music = None;
        self.region = None;
        self.track = None;
    }

    fn sample(&mut self, vfs: &Vfs, path: &str) -> Option<Sample> {
        let load = || {
            let bytes: Arc<[u8]> = vfs.read(path)?.into();
            let loud = loudness(Decoder::new(Cursor::new(bytes.clone())).ok()?);
            Some((bytes, loud))
        };
        (self.cache.entry(path.to_ascii_lowercase()))
            .or_insert_with(load)
            .clone()
    }

    /// Loops the wind in `path` as hard as it blows, 0 to 1, `height` loud at 1. The recordings
    /// begin softly, so it comes in just before their loudest part.
    pub fn wind(&mut self, vfs: &Vfs, path: &'static str, height: f32, strength: f32) {
        if strength <= 0.0 || self.sink.is_none() {
            self.wind = None;
            return;
        }
        let Some((bytes, (loud, at))) = self.sample(vfs, path) else {
            return;
        };
        let volume = self.effects_gain * strength * gain_of(height - loud);
        if let Some((playing, player)) = &self.wind
            && *playing == path
        {
            player.set_volume(volume);
        } else if let Ok(source) = Decoder::new_looped(Cursor::new(bytes)) {
            let start = std::time::Duration::from_millis((at * 100).saturating_sub(300));
            let source = source.skip_duration(start);
            self.wind = self.player(source, volume).map(|p| (path, p));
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

    /// `share` is how much of it is heard from where it plays.
    fn effect(&mut self, vfs: &Vfs, path: &str, gain: f32, share: f32, speed: f32, delay_ms: u64) {
        if self.sink.is_none() {
            return;
        }
        let Some((bytes, (loud, _))) = self.sample(vfs, path) else {
            return;
        };
        let gain = gain.min(gain_of(LOUDEST - loud)) * share;
        if let Ok(source) = Decoder::new(Cursor::new(bytes)) {
            let source = source
                .speed(speed)
                .amplify(gain)
                .delay(std::time::Duration::from_millis(delay_ms));
            self.playing.retain(|p| !p.empty());
            self.playing.extend(self.player(source, self.effects_gain));
        }
    }

    pub(crate) fn contact(&mut self, vfs: &Vfs, strike: Strike, critical: bool, now: f64) {
        if self.sink.is_none() || now < self.next_critical || (!critical && now < self.next_hit) {
            return;
        }
        self.next_hit = now + 100.;
        let pitch = self.variation.range(94, 106) as f32 / 100.;
        let (path, gain, speed) = match strike {
            Strike::Melee => {
                self.last_cut = (self.last_cut + self.variation.range(1, 2)) % 3;
                match self.last_cut {
                    0 => ("sound/attack024.wav", 0.33, 1.05),
                    1 => ("sound/attack030.wav", 0.22, 0.85),
                    _ => ("sound/attack012.wav", 0.36, 0.86),
                }
            }
            Strike::Arrow => ("sound/attack012.wav", 0.34, 1.14),
            Strike::Magic => ("sound/attack004.wav", 0.42, 0.84),
        };
        self.effect(vfs, path, gain, 1., speed * pitch, 0);
        if critical {
            self.next_critical = now + 140.;
            self.effect(vfs, "sound/attack006.wav", 0.20, 1., 0.8 * pitch, 9);
        }
        let layer = self
            .resonances
            .entry((strike, critical))
            .or_insert_with(|| strike.resonance(critical))
            .clone();
        self.playing
            .extend(self.player(layer.speed(pitch), self.effects_gain));
    }

    pub fn monster_death(&mut self, vfs: &Vfs, look: u32, now: f64) {
        let gap = now - self.last_death;
        if gap < 250. {
            return;
        }
        self.last_death = now;
        let pitch = self.variation.range(88, 104) as f32 / 100.;
        if now - self.last_voice >= 3200.
            && let Some(path) = action_sound(&self.actions, look, 999, 330).map(str::to_owned)
        {
            self.last_voice = now;
            self.effect(vfs, &path, 0.18, 1., pitch, 115);
        }
        if gap > 650. {
            self.effect(vfs, "sound/attack013.wav", 0.23, 1., 0.73 * pitch, 105);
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
        let times = self
            .impacts
            .entry(path.to_owned())
            .or_insert([f64::NEG_INFINITY; 2]);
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

    /// Looks up `<body|look>.<weapon/1000|999>.<action>` in `ActionSound.ini`.
    pub fn action(&mut self, vfs: &Vfs, body: u32, stance: u32, action: u32) {
        if let Some(path) = action_sound(&self.actions, body, stance, action).map(str::to_owned) {
            let gain = match action {
                130 | 131 => 0.42,
                401..=409 => 0.35,
                _ => 1.,
            };
            if path.starts_with("sound/tsword_") {
                let speed = self.variation.range(82, 102) as f32 / 100.;
                self.effect(vfs, "sound/sword_m04.wav", 0.24, 1., speed, 0);
                self.effect(vfs, &path, 0.085, 1., speed, 23);
            } else {
                self.effect(vfs, &path, gain, 1., 1., 0);
            }
        }
    }

    /// Updates area background music from `maps.toml` (`now` in ms).
    pub fn update(&mut self, vfs: &Vfs, cell: IVec2, now: f64) {
        if self.sink.is_none() || self.regions.is_empty() {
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
        vfs: &Vfs,
        path: &str,
        duration: f64,
        index: Option<usize>,
        start: f64,
    ) {
        if self.sink.is_none() {
            return;
        }
        let Some(source) = (vfs.read(path)).and_then(|b| Decoder::new(Cursor::new(b)).ok()) else {
            return;
        };
        self.music = self.player(source, 0.0);
        self.track = Some(Track::Playing {
            start,
            duration,
            scale: music_scale(path),
            index,
        });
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
