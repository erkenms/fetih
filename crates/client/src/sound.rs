use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;

use glam::IVec2;
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player};
use tq::Vfs;

const CLICK: &str = "sound/btnclick.wav";
const MUSIC_VOL: f32 = 0.5;
const FADE_S: f64 = 5.0;

struct Region {
    bounds: Vec<(IVec2, IVec2)>,
    title: Option<(String, f64)>,
    tracks: Vec<(String, f64)>,
    delay: f64,
}

impl Region {
    fn contains(&self, cell: IVec2) -> bool {
        self.bounds
            .iter()
            .any(|&(origin, size)| cell.cmpge(origin).all() && cell.cmplt(origin + size).all())
    }
}

fn region_at(regions: &[Region], current: Option<usize>, cell: IVec2) -> Option<usize> {
    // The city can overlap the shore. Keep the current track in other overlaps.
    regions
        .iter()
        .position(|r| r.title.is_some() && r.contains(cell))
        .or_else(|| current.filter(|&i| regions[i].contains(cell)))
        .or_else(|| regions.iter().position(|r| r.contains(cell)))
}

enum Track {
    Playing {
        start: f64,
        duration: f64,
        /// `None` while playing `title`, `Some(i)` for `tracks[i]`.
        index: Option<usize>,
    },
    Waiting {
        until: f64,
        next: usize,
    },
}

pub struct Sound {
    sink: Option<MixerDeviceSink>,
    actions: HashMap<(u32, u32, u32), String>,
    cache: HashMap<String, Option<Arc<[u8]>>>,
    regions: Vec<Region>,
    music: Option<Player>,
    /// A sandstorm's wind.
    storm: Option<Player>,
    region: Option<usize>,
    track: Option<Track>,
    impacts: HashMap<String, f64>,
}

impl Sound {
    pub fn load(vfs: &Vfs, map: net::MapId, headless: bool) -> Self {
        let sink = (!headless)
            .then(|| {
                let mut s = DeviceSinkBuilder::open_default_sink().ok()?;
                s.log_on_drop(false);
                Some(s)
            })
            .flatten();
        let (actions, regions) = if sink.is_some() {
            let actions = vfs
                .read("ini/ActionSound.ini")
                .map(|d| parse_actions(&d))
                .unwrap_or_default();
            (actions, load_regions(vfs, map))
        } else {
            (HashMap::new(), Vec::new())
        };
        Self {
            sink,
            actions,
            cache: HashMap::new(),
            regions,
            music: None,
            storm: None,
            region: None,
            track: None,
            impacts: HashMap::new(),
        }
    }

    /// The hero creation screens': `music.mp3` looped at `selectCharacter.ini`'s volume, 40.
    pub fn title(vfs: &Vfs, headless: bool) -> Self {
        let mut sound = Self::load(vfs, data::get().start.map, true);
        if headless {
            return sound;
        }
        sound.sink = DeviceSinkBuilder::open_default_sink().ok().map(|mut s| {
            s.log_on_drop(false);
            s
        });
        let Some(sink) = &sound.sink else {
            return sound;
        };
        if let Some(bytes) = vfs.read("sound/music.mp3")
            && let Ok(source) = Decoder::new_looped(Cursor::new(bytes))
        {
            let player = Player::connect_new(sink.mixer());
            player.set_volume(0.4);
            player.append(source);
            sound.music = Some(player);
        }
        sound
    }

    pub fn set_map(&mut self, vfs: &Vfs, map: net::MapId) {
        if self.sink.is_some() {
            self.regions = load_regions(vfs, map);
        }
        self.music = None;
        self.region = None;
        self.track = None;
    }

    /// Loops a sandstorm's wind as loud as it blows, 0 to 1; `CSandSys` plays `sand.wav` at
    /// 20 to 140 of 255.
    pub fn storm(&mut self, vfs: &Vfs, strength: f32) {
        let Some(sink) = &self.sink else { return };
        if strength <= 0.0 {
            self.storm = None;
            return;
        }
        let volume = strength * 90.0 / 255.0;
        if let Some(player) = &self.storm {
            player.set_volume(volume);
        } else if let Some(bytes) = vfs.read("sound/sand.wav")
            && let Ok(source) = Decoder::new_looped(Cursor::new(bytes))
        {
            let player = Player::connect_new(sink.mixer());
            player.set_volume(volume);
            player.append(source);
            self.storm = Some(player);
        }
    }

    /// Plays a one-shot sound effect from the client's sound folder.
    pub fn play(&mut self, vfs: &Vfs, path: &str) {
        let Some(sink) = &self.sink else { return };
        let key = path.to_ascii_lowercase();
        let bytes = self
            .cache
            .entry(key)
            .or_insert_with(|| vfs.read(path).map(Arc::from));
        let Some(bytes) = bytes.as_ref().cloned() else {
            return;
        };
        if let Ok(source) = Decoder::new(Cursor::new(bytes)) {
            sink.mixer().add(source);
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

    /// Updates area background music from `MusicRegion.ini` (`now` in ms).
    pub fn update(&mut self, vfs: &Vfs, cell: IVec2, now: f64) {
        if self.sink.is_none() || self.regions.is_empty() {
            return;
        }
        let now_s = now / 1000.0;
        if let Some(next) = region_at(&self.regions, self.region, cell)
            && self.region != Some(next)
        {
            self.region = Some(next);
            let first = if self.regions[next].title.is_some() {
                None
            } else {
                Some(0)
            };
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
                let finished = (duration > 0.0 && elapsed >= duration)
                    || self.music.as_ref().is_none_or(Player::empty);
                if finished {
                    self.music = None;
                    let len = self.regions[ri].tracks.len();
                    if len == 0 {
                        self.track = None;
                    } else {
                        let next = index.map_or(0, |i| (i + 1) % len);
                        let delay = self.regions[ri].delay;
                        self.track = Some(Track::Waiting {
                            until: now_s + delay,
                            next,
                        });
                    }
                } else if let Some(player) = &self.music {
                    let fade_in = (elapsed / FADE_S).clamp(0.0, 1.0);
                    let fade_out = if duration > 0.0 {
                        ((duration - elapsed) / FADE_S).clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                    player.set_volume(MUSIC_VOL * fade_in.min(fade_out) as f32);
                }
            }
            Some(Track::Waiting { until, next }) if now_s >= until => {
                self.start_track(vfs, ri, Some(next), now_s);
            }
            _ => {}
        }
    }

    fn start_track(&mut self, vfs: &Vfs, region: usize, index: Option<usize>, now_s: f64) {
        self.music = None;
        let Some(sink) = &self.sink else { return };
        let r = &self.regions[region];
        let entry = match index {
            None => r.title.as_ref(),
            Some(i) => r.tracks.get(i),
        };
        let Some((path, duration)) = entry.cloned() else {
            self.track = None;
            return;
        };
        let Some(bytes) = vfs.read(&path) else {
            self.track = None;
            return;
        };
        let Ok(source) = Decoder::new(Cursor::new(bytes)) else {
            self.track = None;
            return;
        };
        let player = Player::connect_new(sink.mixer());
        player.set_volume(0.0);
        player.append(source);
        self.music = Some(player);
        self.track = Some(Track::Playing {
            start: now_s,
            duration,
            index,
        });
    }
}

fn action_sound<'a>(
    actions: &'a HashMap<(u32, u32, u32), String>,
    body: u32,
    stance: u32,
    action: u32,
) -> Option<&'a str> {
    // ActionSound.ini omits Ninja Scythe (511) and solo Katana (601), and most
    // stances only list 401..=403 even though attacks cycle through 404.
    let fallback_stance = match stance {
        511 => 510,
        601 => 410,
        _ => stance,
    };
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

fn parse_actions(data: &[u8]) -> HashMap<(u32, u32, u32), String> {
    tq::ini(data)
        .remove("")
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(k, v)| {
            if v.is_empty() || v.eq_ignore_ascii_case("none") {
                return None;
            }
            let mut it = k.split('.');
            let (a, b, c) = (
                it.next()?.parse().ok()?,
                it.next()?.parse().ok()?,
                it.next()?.parse().ok()?,
            );
            Some(((a, b, c), v))
        })
        .collect()
}

/// `ini/MusicRegion.ini` gives music by the client's map number: that of the map's art.
fn music_id(vfs: &Vfs, map: net::MapId) -> u32 {
    tq::map::find_art(vfs, &map.get().art).map_or(0, |info| info.id)
}

fn load_regions(vfs: &Vfs, map: net::MapId) -> Vec<Region> {
    let map_id = music_id(vfs, map);
    let mut regions = vfs
        .read("ini/MusicRegion.ini")
        .map(|d| parse_regions(&d, map_id))
        .unwrap_or_default();
    // MusicRegion still places the town on the old plain. On n-newplain the
    // type-4 TwinCity rectangles in region.ini cover the town and its gates.
    if map.get().art == "n-newplain"
        && let Some(town) = regions.iter_mut().find(|r| r.title.is_some())
        && let Some(data) = vfs.read("ini/region.ini")
    {
        let bounds: Vec<_> = String::from_utf8_lossy(&data)
            .lines()
            .filter_map(|line| {
                let fields: Vec<_> = line.split_ascii_whitespace().take(7).collect();
                let &[id, "4", x, y, w, h, "TwinCity"] = fields.as_slice() else {
                    return None;
                };
                if id.parse::<u32>().ok()? != map_id {
                    return None;
                }
                Some((
                    IVec2::new(x.parse().ok()?, y.parse().ok()?),
                    IVec2::new(w.parse().ok()?, h.parse().ok()?),
                ))
            })
            .collect();
        if !bounds.is_empty() {
            // The former town is now open ground beyond the east gate.
            let old = std::mem::replace(&mut town.bounds, bounds);
            if let Some(plain) = regions.iter_mut().find(|r| r.title.is_none()) {
                plain.bounds.extend(old);
            }
        }
    }
    regions
}

fn parse_regions(data: &[u8], map_id: u32) -> Vec<Region> {
    let mut sections: Vec<_> = tq::ini(data).into_iter().collect();
    sections.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out = Vec::new();
    for (_, kv) in sections {
        let int = |k: &str| kv.get(k).and_then(|v| v.parse::<i32>().ok());
        if int("mapid") != Some(map_id as i32) {
            continue;
        }
        let (Some(x), Some(y), Some(cx), Some(cy)) = (
            int("bound_x"),
            int("bound_y"),
            int("bound_cx"),
            int("bound_cy"),
        ) else {
            continue;
        };
        let path = |k: &str| {
            kv.get(k)
                .filter(|v| !v.is_empty() && !v.eq_ignore_ascii_case("null"))
                .cloned()
        };
        let secs = |k: &str| kv.get(k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
        let title = path("titlemusic").map(|p| (p, secs("titlemusictime")));
        let amount = int("amount").unwrap_or(0).max(0) as usize;
        let mut tracks = Vec::with_capacity(amount);
        for i in 0..amount {
            if let Some(p) = path(&format!("music{i}")) {
                tracks.push((p, secs(&format!("musictime{i}"))));
            }
        }
        if title.is_none() && tracks.is_empty() {
            continue;
        }
        out.push(Region {
            bounds: vec![(IVec2::new(x, y), IVec2::new(cx, cy))],
            title,
            tracks,
            delay: secs("delaytime"),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_sounds_parse_and_decode() {
        let root = tq::client_dir();
        if !root.join("c3.wdf").exists() {
            return;
        }
        let vfs = Vfs::open(&root).unwrap();
        let actions = parse_actions(&vfs.read("ini/ActionSound.ini").unwrap());
        for (key, expected) in [
            ((3, 999, 110), "sound/walk.wav"),
            ((3, 999, 120), "sound/runL.wav"),
            ((3, 999, 121), "sound/runR.wav"),
            ((3, 999, 130), "sound/jump.wav"),
        ] {
            assert_eq!(actions.get(&key).map(String::as_str), Some(expected));
        }

        let regions = load_regions(&vfs, net::MapId::by_key("twin_city").unwrap());
        let city = region_at(&regions, None, IVec2::new(300, 278)).unwrap();
        let town = &regions[city];
        assert_eq!(town.title, Some(("sound/music03.mp3".into(), 30.0)));
        assert_eq!(town.delay, 5.0);
        assert_eq!(town.tracks, [("sound/Centralplains.mp3".into(), 67.0)]);
        let shore = region_at(&regions, Some(city), IVec2::new(310, 340)).unwrap();
        assert_eq!(regions[shore].tracks[0].0, "sound/Shore.mp3");
        for (x, y) in [(310, 332), (310, 298), (310, 277), (379, 255)] {
            assert_eq!(
                region_at(&regions, Some(shore), IVec2::new(x, y)),
                Some(city)
            );
        }
        let east = region_at(&regions, Some(city), IVec2::new(383, 255)).unwrap();
        assert_eq!(regions[east].tracks[0].0, "sound/Shore.mp3");
        assert_eq!(
            region_at(&regions, Some(east), IVec2::new(379, 255)),
            Some(city)
        );
        assert_eq!(
            region_at(&regions, Some(city), IVec2::new(310, 298)),
            Some(city)
        );
        assert!(!town.contains(IVec2::new(400, 300)));

        let market = load_regions(&vfs, net::MapId::by_key("market").unwrap());
        let street = &market[region_at(&market, None, IVec2::new(200, 200)).unwrap()];
        assert!(street.title.is_none());
        assert_eq!(street.tracks[0].0, "sound/Jianan.mp3");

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
            "sound/music03.mp3",
            "sound/Centralplains.mp3",
            "sound/Shore.mp3",
            "sound/Jianan.mp3",
        ] {
            let bytes = vfs.read(path).unwrap_or_else(|| panic!("missing {path}"));
            let mut dec =
                Decoder::new(Cursor::new(bytes)).unwrap_or_else(|e| panic!("decode {path}: {e}"));
            assert!(dec.next().is_some(), "empty decode for {path}");
        }
    }

    #[test]
    fn every_weapon_stance_has_decodable_attack_sounds() {
        let root = tq::client_dir();
        if !root.join("c3.wdf").exists() {
            return;
        }
        let vfs = Vfs::open(&root).unwrap();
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
                right.map(|id| rules::gear::Stack { id, amount: 1 });
            inv.worn[rules::gear::Gear::Left as usize] =
                left.map(|id| rules::gear::Stack { id, amount: 1 });
            rules::hero::look(&inv, 3).stance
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
            Some("sound/falchion_m01.wav")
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
