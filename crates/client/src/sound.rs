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
    origin: IVec2,
    size: IVec2,
    title: Option<(String, f64)>,
    tracks: Vec<(String, f64)>,
    delay: f64,
}

impl Region {
    fn contains(&self, cell: IVec2) -> bool {
        cell.cmpge(self.origin).all() && cell.cmplt(self.origin + self.size).all()
    }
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
            region: None,
            track: None,
            impacts: HashMap::new(),
        }
    }

    pub fn set_map(&mut self, vfs: &Vfs, map: net::MapId) {
        if self.sink.is_some() {
            self.regions = load_regions(vfs, map);
        }
        self.music = None;
        self.region = None;
        self.track = None;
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
        let path = self
            .actions
            .get(&(body, stance, action))
            .or_else(|| self.actions.get(&(body, 999, action)))
            .cloned();
        if let Some(path) = path {
            self.play(vfs, &path);
        }
    }

    /// Updates area background music from `MusicRegion.ini` (`now` in ms).
    pub fn update(&mut self, vfs: &Vfs, cell: IVec2, now: f64) {
        if self.sink.is_none() || self.regions.is_empty() {
            return;
        }
        let now_s = now / 1000.0;
        let in_current = self.region.is_some_and(|i| self.regions[i].contains(cell));
        if !in_current && let Some(next) = self.regions.iter().position(|r| r.contains(cell)) {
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
    vfs.read("ini/MusicRegion.ini")
        .map(|d| parse_regions(&d, map_id))
        .unwrap_or_default()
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
            origin: IVec2::new(x, y),
            size: IVec2::new(cx, cy),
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

        let regions = parse_regions(&vfs.read("ini/MusicRegion.ini").unwrap(), 1002);
        let town = regions
            .iter()
            .find(|r| r.contains(IVec2::new(400, 300)))
            .unwrap();
        assert_eq!(town.title.as_ref().unwrap().0, "sound/music03.mp3");
        assert_eq!(town.tracks[0].0, "sound/Centralplains.mp3");
        let shore = regions
            .iter()
            .find(|r| r.contains(IVec2::new(300, 278)))
            .unwrap();
        assert!(shore.title.is_none());
        assert_eq!(shore.tracks[0].0, "sound/Shore.mp3");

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
        ] {
            let bytes = vfs.read(path).unwrap_or_else(|| panic!("missing {path}"));
            let mut dec =
                Decoder::new(Cursor::new(bytes)).unwrap_or_else(|e| panic!("decode {path}: {e}"));
            assert!(dec.next().is_some(), "empty decode for {path}");
        }
    }
}
