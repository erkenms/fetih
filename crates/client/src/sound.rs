use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;

use crate::settings::Preferences;
use glam::IVec2;
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player};
use tq::Vfs;

const CLICK: &str = "sound/btnclick.wav";
const MUSIC_VOL: f32 = 0.5;
const FADE_S: f64 = 5.0;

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
        /// `None` while playing `intro`, `Some(i)` for `tracks[i]`.
        index: Option<usize>,
    },
    Waiting {
        until: f64,
        next: usize,
    },
}

/// The title's music, `selectCharacter.ini`'s 40.
const TITLE_VOL: f32 = 0.4;

pub struct Sound {
    sink: Option<MixerDeviceSink>,
    actions: HashMap<(u32, u32, u32), String>,
    cache: HashMap<String, Option<Arc<[u8]>>>,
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
    impacts: HashMap<String, f64>,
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
        }
    }

    /// The hero creation screens': `music.mp3` looped.
    pub fn title(vfs: &Vfs) -> Self {
        let mut sound = Self::load(vfs, data::get().home().map, false);
        sound.levels(&Preferences::load());
        sound.music = sound.looped(vfs, "sound/music.mp3", TITLE_VOL * sound.music_gain);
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
        // The title's; an area's goes by `update`.
        if let Some(player) = self.music.as_ref().filter(|_| self.track.is_none()) {
            player.set_volume(TITLE_VOL * self.music_gain);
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

    /// Loops the wind in `path` as loud as it blows, 0 to 1; `CSandSys` plays `sand.wav` at
    /// 20 to 140 of 255.
    pub fn wind(&mut self, vfs: &Vfs, path: &'static str, strength: f32) {
        if strength <= 0.0 {
            self.wind = None;
            return;
        }
        let volume = self.effects_gain * strength * 90.0 / 255.0;
        if let Some((playing, player)) = &self.wind
            && *playing == path
        {
            player.set_volume(volume);
        } else {
            self.wind = self.looped(vfs, path, volume).map(|p| (path, p));
        }
    }

    /// Plays a one-shot sound effect from the client's sound folder.
    pub fn play(&mut self, vfs: &Vfs, path: &str) {
        if self.sink.is_none() {
            return;
        }
        let key = path.to_ascii_lowercase();
        let bytes = self
            .cache
            .entry(key)
            .or_insert_with(|| vfs.read(path).map(Arc::from));
        let Some(bytes) = bytes.as_ref().cloned() else {
            return;
        };
        if let Ok(source) = Decoder::new(Cursor::new(bytes)) {
            self.playing.retain(|p| !p.empty());
            self.playing.extend(self.player(source, self.effects_gain));
        }
    }

    // Area spells deliver one impact per recipient in the same update.
    pub fn impact(&mut self, vfs: &Vfs, path: &str, now: f64) {
        if path.is_empty() || self.sink.is_none() {
            return;
        }
        if let Some(last) = self.impacts.get_mut(path) {
            if *last == now {
                return;
            }
            *last = now;
        } else {
            self.impacts.insert(path.to_owned(), now);
        }
        self.play(vfs, path);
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
            self.play(vfs, &path);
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
                    player.set_volume(self.music_gain * MUSIC_VOL * fade_in.min(fade_out) as f32);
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
