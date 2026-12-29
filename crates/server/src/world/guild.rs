//! Guilds: who is in which, and who says so. The one longest in a guild leads it.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use net::{Arg, Down, GuildAct, Line};
use rules::guild::{FROM_LEVEL, MEMBERS, PRICE, best, valid_name, week};
use rules::hunt::KILL;

use super::{Ask, World};
use crate::npc;

/// What a member hunted in `week` and the one before it, in parts of a kill.
#[derive(Clone, Copy, Default)]
pub struct Kills {
    pub week: i64,
    pub now: u32,
    pub before: u32,
}

impl Kills {
    fn in_week(self, week: i64) -> Self {
        let week = week.max(self.week);
        let (now, before) = match week - self.week {
            0 => (self.now, self.before),
            1 => (0, self.now),
            _ => (0, 0),
        };
        Self { week, now, before }
    }
}

#[derive(Default)]
pub(super) struct Guilds {
    /// The members of each guild by its name, the leader first.
    all: HashMap<String, Vec<net::GuildMember>>,
    week: i64,
    /// What members hunted, by their names.
    kills: HashMap<String, Kills>,
    unsaved: HashSet<String>,
    /// The guild that hunted the most last week.
    pub first: Option<String>,
}

impl Guilds {
    pub fn load(db: &crate::db::Db) -> anyhow::Result<Self> {
        let mut guilds = Self::default();
        for (guild, member) in db.guilds()? {
            guilds.all.entry(guild).or_default().push(member);
        }
        guilds.kills = db.guild_kills()?.into_iter().collect();
        Ok(guilds)
    }

    /// Hero `name` was paid for a kill with others, `among` in all.
    pub fn hunted(&mut self, name: &str, among: u32) {
        if let Some(kills) = self.kills.get_mut(name) {
            *kills = kills.in_week(self.week);
            kills.now += KILL / among;
            self.unsaved.insert(name.to_owned());
        }
    }

    /// Each guild that hunted, and how much by `count`, the most first.
    fn standings(&self, count: fn(Kills) -> u32) -> Vec<(u32, &String)> {
        let kills = |m: &net::GuildMember| count(self.kills[&m.name].in_week(self.week));
        let guilds = self.all.iter();
        let guilds = guilds.map(|(g, all)| (best(all.iter().map(kills).collect()) / KILL, g));
        let mut guilds: Vec<_> = guilds.filter(|&(kills, _)| kills > 0).collect();
        guilds.sort_unstable_by_key(|&(kills, guild)| (Reverse(kills), guild));
        guilds
    }

    /// Hero `name`'s guild.
    pub fn of(&self, name: &str) -> Option<&String> {
        let mut guilds = self.all.iter();
        guilds.find_map(|(guild, members)| members.iter().any(|m| m.name == name).then_some(guild))
    }

    fn taken(&self, name: &str) -> bool {
        let name = store::fold(name);
        self.all.keys().any(|guild| store::fold(guild) == name)
    }

    fn leads(&self, guild: &str, name: &str) -> bool {
        self.all[guild].first().is_some_and(|m| m.name == name)
    }
}

impl World {
    pub(super) fn found_guild(&mut self, id: u32, npc_id: u32, name: &str) {
        let name = name.trim();
        let hero = &self.players[&id].hero;
        let refused = if hero.guild.is_some() || hero.level < FROM_LEVEL {
            return;
        } else if self.players[&id].purse() < PRICE {
            "no_silver"
        } else if !valid_name(name) {
            "guild_bad_name"
        } else if crate::names::poses(name) && hero.role < net::Role::Moderator {
            "name_reserved"
        } else if self.guilds.taken(name) {
            "guild_taken"
        } else {
            if !self.enter_guild(id, name) {
                return;
            }
            if !self.pay(id, PRICE, |_| {}) {
                let own = self.players[&id].hero.name.clone();
                self.quit_guild(&own);
                return;
            }
            let founded = Line::new("guild_founded").with(Arg::Name(name.to_owned()));
            self.npc_says(id, npc_id, npc::told(founded));
            return;
        };
        self.npc_says(id, npc_id, npc::told(refused));
    }

    fn enter_guild(&mut self, id: u32, guild: &str) -> bool {
        let hero = &self.players[&id].hero;
        let member = net::GuildMember {
            name: hero.name.clone(),
            level: hero.level,
            body: hero.body,
            face: hero.face,
            online: true,
        };
        if let Err(e) = self.db.join_guild(&member.name, guild) {
            eprintln!("{} joining {guild}: {e:#}", member.name);
            return false;
        }
        let line = Line::new("guild_joined").with(Arg::Name(member.name.clone()));
        let guilds = &mut self.guilds;
        guilds.kills.insert(member.name.clone(), Kills::default());
        guilds.all.entry(guild.into()).or_default().push(member);
        self.set_guild(id, Some(guild.to_owned()));
        self.tell_guild(guild, &Down::Notice(line));
        self.send_guild(guild);
        true
    }

    /// Hero `name`, who may be away, is out of its guild, which ends with its last member.
    pub(super) fn quit_guild(&mut self, name: &str) {
        let Some(guild) = self.guilds.of(name).cloned() else {
            return;
        };
        if let Err(e) = self.db.leave_guild(name) {
            eprintln!("{name} leaving {guild}: {e:#}");
            return;
        }
        let members = self.guilds.all.get_mut(&guild).unwrap();
        members.retain(|m| m.name != name);
        if members.is_empty() {
            self.guilds.all.remove(&guild);
        }
        self.guilds.kills.remove(name);
        self.guilds.unsaved.remove(name);
        // Who leaves takes no gold away in the middle of the week, but the last one does.
        if self.guilds.first.as_ref() == Some(&guild) && !self.guilds.all.contains_key(&guild) {
            self.crown();
        }
        let line = Line::new("guild_left").with(Arg::Name(name.to_owned()));
        self.tell_guild(&guild, &Down::Notice(line));
        self.send_guild(&guild);
        for id in self.heroes_where(|p| p.hero.name == name) {
            self.set_guild(id, None);
            let line = Line::new("guild_out").with(Arg::Name(guild.clone()));
            self.players[&id].tell(Down::Notice(line));
            self.players[&id].tell(Down::Guild(None));
        }
    }

    fn set_guild(&mut self, id: u32, guild: Option<String>) {
        self.clear_requests(id, Ask::Guild);
        self.player(id).hero.guild.clone_from(&guild);
        self.tell_near(id, Down::GuildOf { id, guild });
    }

    /// Tells those of `guild` who are on.
    pub(super) fn tell_guild(&self, guild: &str, what: &Down) {
        let mates = self.heroes_where(|p| p.hero.guild.as_deref() == Some(guild));
        self.tell_heroes(mates, what.clone());
    }

    fn send_guild(&self, guild: &str) {
        let Some(members) = self.guilds.all.get(guild) else {
            return;
        };
        let (name, members) = (guild.to_owned(), members.clone());
        self.tell_guild(guild, &Down::Guild(Some(net::Guild { name, members })));
    }

    /// A new week begins.
    pub(super) fn tick_guilds(&mut self, now: f64) {
        let week = week(npc::day(now));
        if self.guilds.week == week {
            return;
        }
        let started = self.guilds.week == 0;
        self.guilds.week = week;
        self.crown();
        if let Some(first) = self.guilds.first.clone().filter(|_| !started) {
            let line = Line::new("guild_first").with(Arg::Name(first));
            self.tell_heroes(self.heroes_where(|_| true), Down::Notice(line));
        }
    }

    /// Finds who hunted the most last week, among those still in their guilds.
    fn crown(&mut self) {
        let first = self.guilds.standings(|k| k.before);
        let first = first.first().map(|(_, guild)| (*guild).clone());
        if self.guilds.first != first {
            self.guilds.first.clone_from(&first);
            self.tell_heroes(self.heroes_where(|_| true), Down::GuildOfWeek(first));
        }
    }

    pub(super) fn save_guilds(&mut self) {
        let guilds = &mut self.guilds;
        if guilds.unsaved.is_empty() {
            return;
        }
        let kills: Vec<_> = (guilds.unsaved.iter())
            .map(|name| (name.as_str(), guilds.kills[name]))
            .collect();
        match self.db.save_guild_kills(&kills) {
            Ok(()) => guilds.unsaved.clear(),
            Err(e) => eprintln!("saving the guilds' kills: {e:#}"),
        }
    }

    /// Which guilds lead this week, and where `own` stands.
    pub(super) fn guild_week(&self, own: Option<&str>) -> Vec<Line> {
        const SHOWN: usize = 5;
        let mut lines = vec![Line::new("guild_week_story")];
        if let Some(first) = &self.guilds.first {
            lines.push(Line::new("guild_first").with(Arg::Name(first.clone())));
        }
        let mut guilds = self.guilds.standings(|k| k.now);
        if let Some((own, _)) = own.and_then(|own| self.guilds.all.get_key_value(own))
            && guilds.iter().all(|&(_, guild)| guild != own)
        {
            guilds.push((0, own));
        }
        for (i, (kills, guild)) in guilds.into_iter().enumerate() {
            if i < SHOWN || own == Some(guild) {
                let row = Line::new("guild_week_row").with(Arg::Number(i as u32 + 1));
                lines.push(row.with(Arg::Name(guild.clone())).with(Arg::Number(kills)));
            }
        }
        lines
    }

    /// Hero `id` came, or is about to go: its guild sees it.
    pub(super) fn guild_sees(&mut self, id: u32, online: bool) {
        let hero = &self.players[&id].hero;
        let Some(guild) = hero.guild.clone() else {
            return;
        };
        let (name, level, body, face) = (hero.name.clone(), hero.level, hero.body, hero.face);
        let members = self.guilds.all.get_mut(&guild).unwrap();
        let was = members.iter_mut().find(|m| m.name == name).unwrap();
        *was = net::GuildMember {
            name,
            level,
            body,
            face,
            online,
        };
        self.send_guild(&guild);
    }

    pub(super) fn guild_act(&mut self, id: u32, act: GuildAct) {
        let hero = &self.players[&id].hero;
        match act {
            GuildAct::Invite(name) => {
                let Some(guild) = hero.guild.clone() else {
                    return;
                };
                let p = &self.players[&id];
                let Some(other) = self.playing(&name, id).filter(|&other| other != id) else {
                    p.tell(Down::Notice(
                        Line::new("whisper_offline").with(Arg::Name(name)),
                    ));
                    return;
                };
                let q = &self.players[&other].hero;
                if self.guilds.all[&guild].len() >= MEMBERS {
                    p.notice("guild_full");
                } else if !p.heroes.contains(&other) {
                    let line = Line::new("guild_far").with(Arg::Name(q.name.clone()));
                    p.tell(Down::Notice(line));
                } else if q.guild.is_some() {
                    let line = Line::new("guild_has").with(Arg::Name(q.name.clone()));
                    p.tell(Down::Notice(line));
                } else {
                    let sent = Line::new("guild_sent").with(Arg::Name(q.name.clone()));
                    let ask = Down::GuildAsk {
                        from: id,
                        name: hero.name.clone(),
                        guild,
                    };
                    if self.ask(id, other, Ask::Guild, None, ask) {
                        self.players[&id].tell(Down::Notice(sent));
                    }
                }
            }
            GuildAct::Answer { from, accept } => {
                let now = self.now();
                let asked = self.players.get(&from).and_then(|p| p.asks(Ask::Guild, id));
                if asked.is_none_or(|r| now >= r.until) {
                    return;
                }
                let guild = self.players[&from].hero.guild.clone();
                self.clear_matching(from, Ask::Guild, |r| r.to == id);
                let Some(guild) = guild.filter(|_| accept) else {
                    let name = Arg::Name(self.players[&id].hero.name.clone());
                    let line = Line::new("guild_declined").with(name);
                    self.players[&from].tell(Down::Notice(line));
                    return;
                };
                self.agreed(from, Ask::Guild, id);
                if self.guilds.all[&guild].len() >= MEMBERS {
                    self.players[&id].notice("guild_full");
                } else if self.players[&id].hero.guild.is_none() {
                    self.enter_guild(id, &guild);
                }
            }
            GuildAct::Dismiss(name) => {
                let mine = hero.guild.as_ref();
                if mine.is_some_and(|guild| {
                    self.guilds.leads(guild, &hero.name)
                        && self.guilds.of(&name) == Some(guild)
                        && name != hero.name
                }) {
                    self.quit_guild(&name);
                }
            }
        }
    }
}
