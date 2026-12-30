//! Breeding steeds and joining gear, laid out as the client's first `CDlgMountAppend` (`HorseUp/MainBG.dds`).
use super::*;
use rules::gear::{is_steed, steed_lineage};
use rules::{forge, steed};

pub(super) const WINDOW: &str = "0-breed";
pub(super) const WINDOW_SIZE: Vec2 = Vec2::new(342.0, 496.0);
const BOX: f32 = 118.0;
const COLUMNS: [f32; 2] = [28.0, 194.0];
const STEEDS_Y: f32 = 44.0;
const PREVIEWS_Y: f32 = 262.0;
const LINE_Y: f32 = 250.0;
const ARROW: (Vec2, Vec2) = (Vec2::new(151.5, 89.0), Vec2::new(37.0, 27.5));
/// The lineage's orb and bar, and in it the orb's middle and the bar's hollow.
const BAR: (Vec2, Vec2) = (Vec2::new(68.0, 186.0), Vec2::new(262.0, 58.0));
const ORB: Vec2 = Vec2::new(37.0, 27.0);
const HOLLOW: (Vec2, Vec2) = (Vec2::new(54.0, 21.0), Vec2::new(190.0, 16.0));
/// A colour's bar, its hollow a pixel in.
const COLOUR: Vec2 = Vec2::new(100.0, 14.0);
/// Red, blue and green, as the client paints and as players call them.
const COLOURS: [&str; 3] = [
    "data/interface/Style01/HorseUp/OrangeBarPic.dds",
    "data/interface/Style01/HorseUp/GreenBarPic.dds",
    "data/interface/Style01/HorseUp/YellowBarPic.dds",
];
const NAMES: [&str; 3] = ["breed_red", "breed_blue", "breed_green"];
/// Dark enough for white words over it.
const DEEP: [f32; 4] = [0.35, 0.35, 0.35, 1.0];
const FAINT: [f32; 4] = kit::rgb(0x5c, 0x84, 0x98);
const GAIN: [f32; 4] = kit::rgb(0x8c, 0xff, 0x7a);
const WON: &str = "upequipwin";

#[derive(Default)]
pub(super) struct BreedUi {
    /// It joins gear, not steeds.
    gear: bool,
    /// The bag slots put in, and their stacks.
    major: Option<(usize, Stack)>,
    minor: Option<(usize, Stack)>,
    /// Breeding for the new breed or the major's own, once the player agrees.
    ask: Option<bool>,
    won_at: Option<f64>,
}

impl Ui {
    pub fn open_breed(&mut self, gear: bool) {
        let opened = self.npc_opens_bag();
        self.close_shop();
        self.breed = Some(BreedUi {
            gear,
            ..BreedUi::default()
        });
        self.bag = true;
        self.shop_bag = opened;
    }

    /// The steeds asked for were bred: the major one stays for the next.
    pub fn bred(&mut self, now: f64) {
        self.sounds.push("sound/AddPoint.wav");
        let bag = &self.inv.bag;
        if let Some(b) = &mut self.breed {
            b.major = (b.major).and_then(|(slot, _)| Some((slot, bag[slot]?)));
            b.minor = None;
            b.won_at = Some(now);
        }
    }

    /// The major and the minor steed put in, if the bag still has them there.
    fn breed_steeds(&self) -> [Option<(usize, Stack)>; 2] {
        let lies = |put: Option<(usize, Stack)>| put.filter(|&(i, s)| self.inv.bag[i] == Some(s));
        self.breed
            .as_ref()
            .map_or([None; 2], |b| [b.major, b.minor].map(lies))
    }

    fn breed_previews_of(steeds: [Option<Stack>; 2]) -> [Option<Stack>; 2] {
        let [Some(major), Some(minor)] = steeds else {
            return [None; 2];
        };
        if !is_steed(major.id) {
            return [forge::join(major, minor), None];
        }
        [false, true].map(|new| steed::breed(major, minor, new))
    }

    /// The major steed bred, of its own breed and of the new one.
    pub(super) fn breed_previews(&self) -> [Option<Stack>; 2] {
        Self::breed_previews_of(self.breed_steeds().map(|put| put.map(|(_, s)| s)))
    }

    pub(super) fn breeding(&self, slot: usize) -> bool {
        let put = self.breed_steeds();
        put.iter().flatten().any(|&(i, _)| i == slot)
    }

    pub(super) fn over_breed(&self) -> bool {
        self.hit(self.mouse)
            .is_some_and(|k| k == WINDOW || k.starts_with("breed-"))
    }

    /// Puts bag slot `slot` in: into the box under the mouse, else the first empty one.
    pub(super) fn breed_put(&mut self, slot: usize) {
        let Some(stack) = self.inv.bag[slot].filter(|_| self.breed.is_some()) else {
            return;
        };
        let [major, minor] = self.breed_steeds();
        if self.reserved(slot) || [major, minor].iter().flatten().any(|&(i, _)| i == slot) {
            return;
        }
        let gear = self.joins_gear();
        if !gear && !is_steed(stack.id) {
            return self.refuse("breed_wrong_item");
        }
        let stone = gear && forge::stone(stack.id).is_some();
        let first = match self.hit(self.mouse) {
            _ if stone => false,
            Some("breed-major") => true,
            Some("breed-minor") => false,
            _ => major.is_none(),
        };
        if gear && !stone && !rules::gear::can_bless(stack.id) {
            return self.refuse("join_wrong_item");
        }
        let put = Some((slot, stack));
        let (major, minor) = if first { (put, minor) } else { (major, put) };
        if !gear && steed::gives(steed_lineage(stack.id)).is_none() && !first {
            return self.refuse("breed_minor_high");
        }
        if let (Some((_, major)), Some((_, minor))) = (major, minor)
            && let Some(why) = match gear {
                true => forge::refuses(major, minor),
                false => steed::refuses(major, minor),
            }
        {
            return self.refuse(why);
        }
        if let Some(b) = &mut self.breed {
            (b.major, b.minor) = (major, minor);
        }
    }

    fn joins_gear(&self) -> bool {
        self.breed.as_ref().is_some_and(|b| b.gear)
    }

    /// Whether the window open takes item `id`.
    pub(super) fn breed_takes(&self, id: u32) -> bool {
        (self.breed.as_ref()).is_some_and(|b| match b.gear {
            true => rules::gear::can_bless(id) || forge::stone(id).is_some(),
            false => is_steed(id),
        })
    }

    pub(super) fn asking_to_breed(&self) -> bool {
        self.breed.as_ref().is_some_and(|b| b.ask.is_some())
    }

    pub(super) fn cancel_breed(&mut self) -> bool {
        (self.breed.as_mut()).is_some_and(|b| b.ask.take().is_some())
    }

    pub(super) fn breed_click(&mut self, key: &str) {
        match key {
            "breed-close" => self.close_shop(),
            "breed-major" => {
                if let Some(b) = &mut self.breed {
                    b.major = None;
                }
            }
            "breed-minor" => {
                if let Some(b) = &mut self.breed {
                    b.minor = None;
                }
            }
            "breed-original" | "breed-new" => {
                if let Some(b) = &mut self.breed {
                    b.ask = Some(key == "breed-new");
                }
            }
            "breed-cancel" => drop(self.cancel_breed()),
            "breed-ok" => {
                if let Some(new) = self.breed.as_mut().and_then(|b| b.ask.take())
                    && let [Some(major), Some(minor)] = self.breed_steeds()
                    && Self::breed_previews_of([Some(major.1), Some(minor.1)])[usize::from(new)]
                        .is_some()
                {
                    self.breed_ask = Some((major, minor, new));
                }
            }
            _ => {}
        }
    }

    pub(super) fn breed_item_under_mouse(&self) -> Option<Stack> {
        let hit = self.hit(self.mouse)?;
        match hit {
            "breed-major" => self.breed_steeds()[0].map(|(_, s)| s),
            "breed-minor" => self.breed_steeds()[1].map(|(_, s)| s),
            "breed-preview 0" | "breed-preview 1" => {
                self.breed_previews()[usize::from(hit == "breed-preview 1")]
            }
            _ => None,
        }
    }

    /// A box with `steed` in it and its name under it, or `word` where it would be.
    fn breed_box(&mut self, pen: &mut Pen, key: &str, at: Vec2, word: &str, steed: Option<Stack>) {
        let size = Vec2::splat(BOX);
        self.item_well(pen, at, size);
        pen.outline(at, size, kit::BRASS_DARK);
        match steed {
            Some(stack) => {
                self.item_picture(pen, stack.id, at, size, 0.0);
                let mut name = data::get()
                    .item(stack.id)
                    .map_or("", |i| &i.name)
                    .to_owned();
                if stack.plus > 0 {
                    name.push_str(&format!(" +{}", stack.plus));
                }
                let middle = at + Vec2::new(BOX / 2.0, BOX + 11.0);
                self.heading(pen, &name, middle, (BOX + 20.0, 13.0), kit::CREAM);
            }
            None => self.heading(pen, data::text(word), at + BOX / 2.0, (100.0, 18.0), FAINT),
        }
        self.touch(key, at, size, true);
    }

    /// The colours of `steed`, and how far each is from `major`'s now.
    fn breed_colours(&self, pen: &mut Pen, at: Vec2, steed: Option<Stack>, major: Option<Stack>) {
        let hollow = COLOUR - 2.0;
        for (i, path) in COLOURS.into_iter().enumerate() {
            let at = at + Vec2::Y * (17.0 * i as f32);
            pen.outline(at, COLOUR, kit::BRASS_DARK);
            pen.fill(at + 1.0, hollow, BLACK);
            let Some(value) = steed.map(|s| steed::colour(s)[i]) else {
                continue;
            };
            let share = f32::from(value) / 255.0;
            // The paint is 96 × 12 of 128 × 16.
            let uv = [0.0, 0.0, 0.75 * share, 0.625];
            if pen.gfx.texture_size(path).is_some() {
                let size = Vec2::new(hollow.x * share, hollow.y);
                pen.f.quad(path, at + 1.0, size, uv, DEEP);
            }
            let was = major.map_or(value, |s| steed::colour(s)[i]);
            let change = i32::from(value) - i32::from(was);
            let mut says = format!("{} {value}", data::text(NAMES[i]));
            if change != 0 {
                says.push_str(&format!(" ({change:+})"));
            }
            let color = if change == 0 { WHITE } else { GAIN };
            let size = (COLOUR.x - 6.0, 11.0);
            self.heading(pen, &says, at + COLOUR / 2.0, size, color);
        }
    }

    fn breed_lineage(&self, pen: &mut Pen, at: Vec2, steeds: [Option<Stack>; 2]) {
        let gear = self.joins_gear();
        let words = match gear {
            true => ["join_plus", ""],
            false => ["breed_lineage", "breed_level"],
        };
        for (i, word) in words.into_iter().enumerate().filter(|(_, w)| !w.is_empty()) {
            let y = if gear { 206.0 } else { 198.0 + 17.0 * i as f32 };
            let pos = at + Vec2::new(18.0, y);
            pen.text(&self.font, data::text(word), pos, PX, kit::CREAM);
        }
        let bar = at + BAR.0;
        Self::art(pen, "lineage_bar", bar, BAR.1);
        let Some(major) = steeds[0] else { return };
        let (lineage, points) = match gear {
            true => (major.plus, major.points),
            false => (steed_lineage(major.id), major.progress),
        };
        let level = lineage.to_string();
        self.heading(pen, &level, bar + ORB, (30.0, 18.0), kit::CREAM);
        let full = gear && lineage == forge::MAX_PLUS;
        let Some(needed) = steed::needs(lineage).filter(|_| !full) else {
            return;
        };
        let gain = steeds[1].and_then(|s| match gear {
            true => forge::holds(s),
            false => steed::gives(steed_lineage(s.id)),
        });
        let (hollow, size) = (bar + HOLLOW.0, HOLLOW.1);
        let path = COLOURS[0];
        let share = |n: u32| (n as f32 / needed as f32).min(1.0);
        for (progress, tint) in [
            (points + gain.unwrap_or(0), [1.0, 1.0, 1.0, 0.45]),
            (points, WHITE),
        ] {
            if pen.gfx.texture_size(path).is_some() {
                let size = Vec2::new(size.x * share(progress), size.y);
                let uv = [0.0, 0.0, 0.75 * share(progress), 0.625];
                pen.f.quad(path, hollow, size, uv, tint);
            }
        }
        let have = data::number(points);
        let plus = gain.map_or(String::new(), |n| format!(" +{}", data::number(n)));
        let of = format!("{have}{plus} / {}", data::number(needed));
        let color = if gain.is_some() { GAIN } else { WHITE };
        self.heading(pen, &of, hollow + size / 2.0, (size.x - 8.0, 12.0), color);
    }

    pub(super) fn breed_window(
        &mut self,
        pen: &mut Pen,
        effects: &mut crate::effect::EffectDb,
        vfs: &Vfs,
    ) {
        let steeds = self.breed_steeds();
        let Some(b) = &mut self.breed else { return };
        [b.major, b.minor] = steeds;
        if steeds.contains(&None) {
            b.ask = None;
        }
        let (won_at, asking, gear) = (b.won_at, b.ask.is_some(), b.gear);
        let steeds = steeds.map(|put| put.map(|(_, stack)| stack));
        let previews = Self::breed_previews_of(steeds);
        let Some(at) = self.at(WINDOW) else { return };
        self.window(pen, at, WINDOW_SIZE);
        self.touch(WINDOW, at, WINDOW_SIZE, false);
        let middle = at + Vec2::new(WINDOW_SIZE.x / 2.0, 18.0);
        self.heading(
            pen,
            data::text(if gear { "join_title" } else { "breed_title" }),
            middle,
            (250.0, 17.0),
            arena::GOLD,
        );
        self.close_button(
            pen,
            "breed-close",
            at + Vec2::new(WINDOW_SIZE.x - 27.0, 9.0),
        );

        let major_at = at + Vec2::new(COLUMNS[0], STEEDS_Y);
        for (key, x, steed) in [
            ("breed-major", COLUMNS[0], steeds[0]),
            ("breed-minor", COLUMNS[1], steeds[1]),
        ] {
            let word = if x == COLUMNS[0] {
                "breed_major"
            } else {
                "breed_minor"
            };
            self.breed_box(pen, key, at + Vec2::new(x, STEEDS_Y), word, steed);
        }
        Self::art(pen, "breed_arrow", at + ARROW.0, ARROW.1);
        self.breed_lineage(pen, at, steeds);
        let line = Vec2::new(WINDOW_SIZE.x - 32.0, pen.f.hairline());
        pen.fill(at + Vec2::new(16.0, LINE_Y), line, kit::BRASS_DARK);

        let columns = match gear {
            true => vec![(WINDOW_SIZE.x - BOX) / 2.0],
            false => COLUMNS.to_vec(),
        };
        for (i, (x, steed)) in columns.into_iter().zip(previews).enumerate() {
            let place = at + Vec2::new(x, PREVIEWS_Y);
            let (preview_key, key, word) = [
                ("breed-preview 0", "breed-original", "breed_original"),
                ("breed-preview 1", "breed-new", "breed_new"),
            ][i];
            self.breed_box(pen, preview_key, place, "bless_preview", steed);
            let bars = place + Vec2::new((BOX - COLOUR.x) / 2.0, BOX + 24.0);
            let word = if gear { "join" } else { word };
            if !gear {
                self.breed_colours(pen, bars, steed, steeds[0]);
            }
            let look = if steed.is_some() { Look::Up } else { Look::Off };
            let button = Vec2::new(
                (BOX - arena::SMALL.x) / 2.0,
                if gear { BOX + 32.0 } else { BOX + 80.0 },
            );
            let button = (place + button, arena::SMALL);
            self.word_button(pen, key, button, data::text(word), look);
        }
        if let Some(since) = won_at {
            let age = self.clock - since;
            if effects.period(vfs, WON).is_some_and(|p| age < p) {
                // Made for a box of 64.
                let scale = BOX / 64.0;
                effects.draw_screen(vfs, pen.gfx, pen.f, WON, major_at, scale, age, false);
            } else if let Some(b) = &mut self.breed {
                b.won_at = None;
            }
        }
        if let ([Some(major), Some(minor)], true) = (steeds, asking) {
            let name = |s: Stack| data::get().item(s.id).map_or("", |i| i.name.as_str());
            let ask = data::text(if gear { "join_ask" } else { "breed_ask" })
                .replacen("%s", name(minor), 1)
                .replacen("%s", name(major), 1);
            self.confirm(pen, WINDOW, &ask, ["breed-ok", "breed-cancel"]);
        }
    }
}
