//! A game master's world edits: made at once, and written into `data/` (comments
//! and order kept) to be committed.

use std::collections::VecDeque;
use std::mem::swap;

use anyhow::{Context, Result, ensure};
use glam::IVec2;
use net::{Cell, Down, MapId, NpcEdit, PortalEdit, SpawnArea};
use toml_edit::{Array, DocumentMut, InlineTable, Item, Table, TableLike, Value};

use super::{Spawn, VIEW, World, far};
use crate::npc::{Npc, Reply};
use crate::outbox::tell_all;

#[derive(Default)]
pub(super) struct History {
    undo: VecDeque<Edit>,
    redo: Vec<Edit>,
}

struct Edit {
    files: Vec<Rewrite>,
    change: Change,
}

/// A file of `data/`, as it was and as an edit leaves it.
struct Rewrite {
    file: String,
    before: String,
    after: String,
}

enum Change {
    Cells(MapId, Vec<Cell>),
    Npc(u32, Option<Npc>),
    /// Undone together, as when a camp moves.
    Spawns(Vec<(usize, Option<Spawn>)>),
    Portals(MapId, Vec<data::Exit>),
    Revive(MapId, Option<data::Place>),
}

impl Change {
    fn file(&self) -> &'static str {
        match self {
            Self::Npc(..) => "npcs.toml",
            Self::Spawns(..) => "spawns.toml",
            _ => "maps.toml",
        }
    }
}

fn monster(key: &str) -> Result<&'static data::Monster> {
    let kind = data::get().monsters.get(key);
    kind.with_context(|| format!("no monster {key}"))
}

impl World {
    pub(super) fn set_blocked(
        &mut self,
        gm: u32,
        map: MapId,
        mut cells: Vec<Cell>,
        blocked: bool,
    ) -> Result<()> {
        ensure!(self.players[&gm].hero.map == map, "map changed");
        ensure!(cells.len() <= net::MAX_STROKE, "Stroke too long");
        cells.sort_unstable();
        cells.dedup();
        let grid = self.map(map).context("missing map")?;
        ensure!(
            cells
                .iter()
                .all(|&c| grid.at(IVec2::from_array(c)).is_some()),
            "outside map"
        );
        cells.retain(|&c| grid.walkable(IVec2::from_array(c)) == blocked);
        if cells.is_empty() {
            return Ok(());
        }
        if blocked {
            let protected = |p: &data::Place| p.map == map && cells.binary_search(&p.at).is_ok();
            ensure!(
                !self.map_revives.values().flatten().any(protected),
                "Move the revive point first"
            );
        }
        ensure!(self.data_dir.is_some(), "No local data directory");
        let mut changes = self.cells[&map].clone();
        for &at in &cells {
            if changes.remove(&at).is_none() {
                changes.insert(at, blocked);
            }
        }
        self.write(gm, Change::Cells(map, cells.clone()), |doc| {
            let table = map_table(doc, map.key())?;
            for (key, value) in [("blocked", true), ("open", false)] {
                let mut list = Array::new();
                for (&c, &b) in &changes {
                    if b == value {
                        let mut row = cell(c);
                        row.decor_mut().set_prefix("\n    ");
                        list.push_formatted(row);
                    }
                }
                list.set_trailing_comma(true);
                list.set_trailing("\n");
                if list.is_empty() {
                    table.remove(key);
                } else {
                    set(table, key, list);
                }
            }
            Ok(())
        })?;
        self.flip_cells(map, &cells);
        Ok(())
    }

    fn flip_cells(&mut self, map: MapId, cells: &[Cell]) {
        let grid = self.maps.get_mut(&map).unwrap().as_mut().unwrap();
        let overrides = self.cells.get_mut(&map).unwrap();
        let mut changes = Vec::new();
        for &at in cells {
            let i = grid.at(IVec2::from_array(at)).unwrap();
            grid.blocked[i] ^= true;
            if overrides.remove(&at).is_none() {
                overrides.insert(at, grid.blocked[i]);
            }
            changes.push((at, grid.blocked[i]));
        }
        grid.rebuild_regions();
        self.tell_everyone(Down::Cells { map, changes });
    }

    pub(super) fn place_npc(&mut self, gm: u32, id: u32, edit: NpcEdit, cell: Cell) -> Result<()> {
        let map = self.players[&gm].hero.map;
        let npc = self.npc_on(map, id)?;
        let (old_key, from, shop) = (npc.key.clone(), npc.cell, !npc.shop.is_empty());
        let key = &edit.key;
        ensure!(valid_key(key), "a key is lowercase letters, digits and _");
        ensure!(
            *key == old_key || self.npcs.values().all(|n| n.key != *key),
            "{key} is taken"
        );
        ensure!(!edit.name.trim().is_empty(), "a name is needed");
        ensure!(!(shop && edit.face.is_some()), "shops have no face");
        let to = IVec2::from_array(cell);
        self.map(map)
            .and_then(|m| m.at(to))
            .context("outside map")?;
        self.write_npc(
            gm,
            Change::Npc(id, Some(self.npcs[&id].clone())),
            &old_key,
            Some(&edit),
            |doc| put_npc(doc, &old_key, &edit, map, cell),
        )?;
        let npc = self.npcs.get_mut(&id).unwrap();
        (npc.key, npc.name, npc.look, npc.dir, npc.face, npc.cell) = (
            edit.key,
            edit.name.trim().to_string(),
            edit.look,
            edit.dir % 8,
            edit.face,
            to,
        );
        self.npc_blocks.move_role(id, (map, from), (map, to));
        for p in self.players.values_mut() {
            if p.talking_npc == Some(id) && (p.hero.map != map || far(p.cell(), to) > VIEW) {
                Self::close_npc(&self.npcs, p);
            }
        }
        self.show_npc(id, from);
        self.tell_editable(map);
        Ok(())
    }

    pub(super) fn add_editor_npc(&mut self, gm: u32, mut edit: NpcEdit, cell: Cell) -> Result<()> {
        let map = self.players[&gm].hero.map;
        self.map(map)
            .and_then(|m| m.at(IVec2::from_array(cell)))
            .context("outside map")?;
        let free = |k: &str| valid_key(k) && self.npcs.values().all(|n| n.key != k);
        if !free(&edit.key) {
            edit.key = (1..)
                .map(|n| format!("{}_npc_{n}", map.key()))
                .find(|k| free(k))
                .unwrap();
        }
        edit.name = edit.name.trim().to_string();
        ensure!(!edit.name.is_empty(), "a name is needed");
        edit.dir %= 8;
        let key = edit.key.clone();
        let id = self.npcs.keys().max().map_or(1, |id| id + 1);
        self.write_npc(gm, Change::Npc(id, None), &key, Some(&edit), |doc| {
            put_npc(doc, &key, &edit, map, cell)
        })?;
        let mut npc = Npc::new(
            id,
            edit.name,
            edit.look,
            edit.dir,
            map,
            IVec2::from_array(cell),
            |_, _, _| Reply::Close,
        );
        npc.face = edit.face;
        npc.key = key;
        let at = npc.cell;
        self.add_npc(npc);
        self.show_npc(id, at);
        self.tell_editable(map);
        Ok(())
    }

    pub(super) fn remove_npc(&mut self, gm: u32, id: u32) -> Result<()> {
        let map = self.players[&gm].hero.map;
        let npc = self.npc_on(map, id)?.clone();
        let key = npc.key.clone();
        let change = Change::Npc(id, Some(npc));
        self.write_npc(gm, change, &key, None, |doc| {
            doc.remove(&key).with_context(|| format!("no [{key}]"))?;
            Ok(())
        })?;
        self.take_npc(id);
        self.tell_editable(map);
        Ok(())
    }

    fn npc_on(&self, map: MapId, id: u32) -> Result<&Npc> {
        let npc = self.npcs.get(&id).filter(|n| n.map == map);
        npc.context("no such NPC here")
    }

    pub(super) fn take_npc(&mut self, id: u32) -> Npc {
        for p in self.players.values_mut() {
            if p.talking_npc == Some(id) {
                Self::close_npc(&self.npcs, p);
            }
            if p.npcs.remove(&id) {
                p.tell(Down::NpcGone(id));
            }
        }
        let npc = self.npcs.remove(&id).unwrap();
        self.npc_blocks.remove(id, npc.map, npc.cell);
        npc
    }

    /// Shows NPC `id`, maybe changed or moved from `from`, to everyone who sees it now, and
    /// hides it from those who no longer do.
    fn show_npc(&mut self, id: u32, from: IVec2) {
        let npc = &self.npcs[&id];
        let near: super::IdSet = self
            .player_blocks
            .near(npc.map, from, VIEW)
            .chain(self.player_blocks.near(npc.map, npc.cell, VIEW))
            .map(|(hero, _)| hero)
            .collect();
        for hero in near {
            let p = self.players.get_mut(&hero).unwrap();
            if p.hero.map == npc.map && far(p.cell(), npc.cell) <= VIEW {
                p.npcs.insert(id);
                p.tell(npc.appearance());
            } else if p.npcs.remove(&id) {
                p.tell(Down::NpcGone(id));
            }
        }
    }

    pub(super) fn place_spawn(&mut self, gm: u32, id: Option<u32>, area: SpawnArea) -> Result<()> {
        let map = self.players[&gm].hero.map;
        let kind = monster(&area.monster)?;
        ensure!(
            (0..=60).contains(&area.spread) && area.amount <= 100 && area.respawn_secs > 0,
            "out of range"
        );
        let spawn = match id {
            Some(id) => {
                let s = self
                    .spawns
                    .get(id as usize)
                    .filter(|s| s.map == map && s.toml.is_some())
                    .context("no such spawn here")?;
                (id as usize, s.toml.unwrap())
            }
            None => (
                self.spawns.len(),
                self.spawns
                    .iter()
                    .filter(|s| s.map == map && s.toml.is_some())
                    .count(),
            ),
        };
        let old = self.spawns.get(spawn.0).cloned();
        let new = Spawn {
            dir: area.dir % 8,
            map,
            at: IVec2::from_array(area.at),
            spread: area.spread,
            amount: area.amount,
            respawn_ms: f64::from(area.respawn_secs) * 1000.0,
            kind,
            toml: Some(spawn.1),
            camp: (!area.camp.is_empty()).then(|| area.camp.clone()),
            walled_from: old.as_ref().map_or(Vec::new(), |s| s.walled_from.clone()),
            once: false,
        };
        ensure!(
            area.camp.is_empty() || !kind.guard && !kind.passive,
            "a camp has only monsters that fight"
        );
        self.has_ground(&new)?;
        self.camps_fit(map, &[spawn.0], &[&new])?;
        self.write(gm, Change::Spawns(vec![(spawn.0, old)]), |doc| {
            put_spawn(doc, map.key(), spawn.1, &area)
        })?;
        self.set_spawn(spawn.0, new);
        self.restock(spawn.0);
        self.tell_editable(map);
        Ok(())
    }

    /// Whether one at its post has ground to stand on.
    fn has_ground(&mut self, s: &Spawn) -> Result<()> {
        ensure!(
            s.spread > 0 || self.walkable(s.map, s.at),
            "{} can't stand at {}, {}",
            s.kind.name,
            s.at.x,
            s.at.y
        );
        Ok(())
    }

    /// Whether the map's camps stand far enough apart with `new` spawns in place of `old`.
    fn camps_fit(&self, map: MapId, old: &[usize], new: &[&Spawn]) -> Result<()> {
        let kept = (self.spawns.iter().enumerate())
            .filter(|(i, s)| s.map == map && s.toml.is_some() && !old.contains(i))
            .map(|(_, s)| s);
        let posts: Vec<data::Post> = kept
            .chain(new.iter().copied())
            .filter_map(|s| {
                Some(data::Post {
                    map,
                    camp: s.camp.as_deref()?,
                    at: s.at.to_array(),
                    spread: s.spread,
                    walled_from: &s.walled_from,
                })
            })
            .collect();
        data::camps_apart(&posts).map_err(anyhow::Error::msg)
    }

    pub(super) fn change_camp(&mut self, gm: u32, camp: &str, name: &str, by: Cell) -> Result<()> {
        ensure!(!name.is_empty(), "a camp needs a name");
        let map = self.players[&gm].hero.map;
        ensure!(
            name == camp || !self.camps.contains_key(&(map, name.to_owned())),
            "there is a camp {name} here"
        );
        let moved: Vec<(usize, Spawn)> = (self.spawns.iter().enumerate())
            .filter(|(_, s)| s.map == map && s.toml.is_some() && s.camp.as_deref() == Some(camp))
            .map(|(i, s)| {
                let at = s.at + IVec2::from_array(by);
                let camp = Some(name.to_owned());
                (
                    i,
                    Spawn {
                        at,
                        camp,
                        ..s.clone()
                    },
                )
            })
            .collect();
        ensure!(!moved.is_empty(), "no camp {camp} here");
        for (_, s) in &moved {
            self.has_ground(s)?;
        }
        let ids: Vec<usize> = moved.iter().map(|m| m.0).collect();
        let new: Vec<&Spawn> = moved.iter().map(|m| &m.1).collect();
        self.camps_fit(map, &ids, &new)?;
        let old = moved
            .iter()
            .map(|&(i, _)| (i, Some(self.spawns[i].clone())));
        self.write(gm, Change::Spawns(old.collect()), |doc| {
            for (_, s) in &moved {
                edit_row(doc.as_table_mut(), map.key(), s.toml.unwrap(), |row| {
                    set(row, "at", cell(s.at.to_array()));
                    set(row, "camp", name);
                })?;
            }
            Ok(())
        })?;
        for (i, s) in moved {
            self.set_spawn(i, s);
            self.restock(i);
        }
        self.tell_editable(map);
        Ok(())
    }

    pub(super) fn remove_spawn(&mut self, gm: u32, id: u32) -> Result<()> {
        let map = self.players[&gm].hero.map;
        let index = self
            .spawns
            .get(id as usize)
            .filter(|s| s.map == map)
            .and_then(|s| s.toml)
            .context("no such spawn here")?;
        self.camps_fit(map, &[id as usize], &[])?;
        self.write(
            gm,
            Change::Spawns(vec![(id as usize, Some(self.spawns[id as usize].clone()))]),
            |doc| {
                let list = doc
                    .get_mut(map.key())
                    .and_then(Item::as_array_mut)
                    .context("no spawns for the map")?;
                ensure!(index < list.len(), "no spawn {index}");
                list.remove(index);
                Ok(())
            },
        )?;
        self.replace_spawn(id as usize, None);
        Ok(())
    }

    fn replace_spawn(&mut self, id: usize, saved: Option<Spawn>) -> Option<Spawn> {
        let map = self.spawns[id].map;
        let current = self.spawns[id].toml.map(|_| self.spawns[id].clone());
        let old = self.spawns[id].toml;
        let new = saved.as_ref().and_then(|s| s.toml);
        for s in self.spawns.iter_mut().filter(|s| s.map == map) {
            if let Some(i) = &mut s.toml {
                match (old, new) {
                    (None, Some(n)) if *i >= n => *i += 1,
                    (Some(n), None) if *i > n => *i -= 1,
                    _ => {}
                }
            }
        }
        if let Some(spawn) = saved {
            self.spawns[id] = spawn;
        } else {
            self.spawns[id].toml = None;
            self.spawns[id].amount = 0;
        }

        self.restock(id);
        self.tell_editable(map);
        current
    }

    pub(super) fn spawn_monster(&mut self, gm: u32, monster: String, cell: Cell) -> Result<()> {
        let map = self.players[&gm].hero.map;
        let kind = self::monster(&monster)?;
        ensure!(self.walkable(map, IVec2::from_array(cell)), "not walkable");
        let at = IVec2::from_array(cell);
        self.spawns.push(Spawn::once(map, at, 0, kind));
        self.restock(self.spawns.len() - 1);
        Ok(())
    }

    pub(super) fn place_portal(
        &mut self,
        gm: u32,
        id: Option<u32>,
        edit: PortalEdit,
    ) -> Result<()> {
        let map = self.players[&gm].hero.map;
        ensure!(
            self.map(map)
                .is_some_and(|m| m.at(IVec2::from_array(edit.at)).is_some()),
            "outside map"
        );
        ensure!(
            self.walkable(edit.to, IVec2::from_array(edit.land)),
            "landing not walkable"
        );
        let len = self.exits.get(&map).map_or(0, Vec::len);
        ensure!(
            id.is_none_or(|id| (id as usize) < len),
            "no such portal here"
        );
        let index = id.map_or(len, |id| id as usize);
        self.write(gm, Change::Portals(map, self.exits[&map].clone()), |doc| {
            put_portal(doc, map.key(), index, &edit)
        })?;
        let exit = data::Exit {
            at: edit.at,
            to: edit.to,
            land: edit.land,
        };
        let list = self.exits.entry(map).or_default();
        if index == list.len() {
            list.push(exit);
        } else {
            list[index] = exit;
        }
        self.set_doors();
        self.tell_portals(map);
        Ok(())
    }

    pub(super) fn remove_portal(&mut self, gm: u32, id: u32) -> Result<()> {
        let map = self.players[&gm].hero.map;
        let index = id as usize;
        let len = self.exits.get(&map).map_or(0, Vec::len);
        ensure!(index < len, "no such portal here");
        self.write(gm, Change::Portals(map, self.exits[&map].clone()), |doc| {
            remove_portal(doc, map.key(), index)
        })?;
        self.exits.get_mut(&map).unwrap().remove(index);
        self.set_doors();
        self.tell_portals(map);
        Ok(())
    }

    pub(super) fn set_revive(&mut self, gm: u32, revive: Option<(MapId, Cell)>) -> Result<()> {
        let map = self.players[&gm].hero.map;
        ensure!(
            revive.is_some() || map.key() != "twin_city",
            "Twin City keeps a default spawn point"
        );
        if let Some((to, c)) = revive {
            ensure!(self.walkable(to, IVec2::from_array(c)), "not walkable");
        }
        self.write(gm, Change::Revive(map, self.map_revives[&map]), |doc| {
            put_revive(doc, map.key(), revive)
        })?;
        self.map_revives
            .insert(map, revive.map(|(map, at)| data::Place { map, at }));
        self.tell_editable(map);
        Ok(())
    }

    pub(super) fn remove_monster(&mut self, id: u32) {
        self.unmark(id);
        let m = self.monsters.remove(&id).unwrap();
        self.monster_blocks.remove(id, m.map, m.cell);
        self.camps.retain(|_, camp| {
            camp.members.retain(|&member| member != id);
            !camp.members.is_empty()
        });
        for p in self.players.values_mut() {
            if p.monsters.remove(&id) {
                p.tell(Down::MonsterGone(id));
            }
        }
    }

    /// Takes away spawn `spawn`'s monsters and, if its map is loaded, puts its amount back.
    fn restock(&mut self, spawn: usize) {
        let its = self.monsters.iter().filter(|(_, m)| m.spawn == spawn);
        for id in its.map(|(&id, _)| id).collect::<Vec<u32>>() {
            self.remove_monster(id);
        }
        let map = self.spawns[spawn].map;
        if self.maps.get(&map).is_some_and(Option::is_some) {
            let now = self.now();
            let thief = self.spawns[spawn].kind.thief;
            for _ in 0..if thief { 0 } else { self.spawns[spawn].amount } {
                self.add_monster(spawn, now);
            }
            for id in self.heroes_where(|p| p.hero.map == map) {
                self.refresh(id);
            }
        }
    }

    pub(super) fn portals(&self, map: MapId) -> Vec<PortalEdit> {
        self.exits
            .get(&map)
            .into_iter()
            .flatten()
            .map(|e| PortalEdit {
                at: e.at,
                to: e.to,
                land: e.land,
            })
            .collect()
    }

    /// Where the map's portals are now, for all on it.
    fn tell_portals(&self, map: MapId) {
        let msg = Down::Portals(self.portals(map));
        let here = self.players.values().filter(|p| p.hero.map == map);
        tell_all(here.filter_map(|p| p.out()), &msg);
        self.tell_editable(map);
    }

    /// The map's NPCs, spawns, portals and spawn points, for a game master.
    pub(super) fn editable(&self, map: MapId) -> Down {
        let mut npcs: Vec<_> = self
            .npcs
            .values()
            .filter(|n| n.map == map)
            .map(|n| (n.id, n.edit(), n.cell.to_array()))
            .collect();
        npcs.sort_by(|a, b| a.1.key.cmp(&b.1.key));
        let spawns = self
            .spawns
            .iter()
            .enumerate()
            .filter(|(_, s)| s.map == map && s.toml.is_some())
            .map(|(i, s)| {
                let area = SpawnArea {
                    monster: s.kind.key.clone(),
                    at: s.at.to_array(),
                    dir: s.dir,
                    spread: s.spread,
                    amount: s.amount,
                    respawn_secs: (s.respawn_ms / 1000.0).round() as u32,
                    camp: s.camp.clone().unwrap_or_default(),
                };
                (i as u32, area)
            })
            .collect();
        let portals = (0..).zip(self.portals(map)).collect();
        let revive = self.map_revives.get(&map).copied().flatten();
        let revive = revive.map(|p| (p.map, p.at));
        Down::Editable {
            npcs,
            spawns,
            portals,
            revive,
        }
    }

    fn tell_editable(&self, map: MapId) {
        let gms = self.heroes_where(|p| p.hero.map == map && p.hero.role.commands());
        if !gms.is_empty() {
            self.tell_heroes(gms, self.editable(map));
        }
    }

    fn write(
        &mut self,
        gm: u32,
        change: Change,
        update: impl FnOnce(&mut DocumentMut) -> Result<()>,
    ) -> Result<()> {
        if self.data_dir.is_none() {
            return Ok(());
        }
        let file = self.rewrite(change.file().into(), edit_toml(update))?;
        self.save(gm, change, vec![file])
    }

    /// As `write`, with NPC `key`'s name in every language: `npc`'s, or none once it's gone.
    fn write_npc(
        &mut self,
        gm: u32,
        change: Change,
        key: &str,
        npc: Option<&NpcEdit>,
        update: impl FnOnce(&mut DocumentMut) -> Result<()>,
    ) -> Result<()> {
        if self.data_dir.is_none() {
            return Ok(());
        }
        let mut files = vec![self.rewrite(change.file().into(), edit_toml(update))?];
        for lang in data::Lang::ALL {
            let file = format!("lang/{}/npcs.toml", lang.code());
            let name = npc.map(|n| (n.key.as_str(), n.name.trim()));
            files.push(self.rewrite(file, |text| {
                Ok(put_name(text, key, name, lang == data::Lang::En))
            })?);
        }
        self.save(gm, change, files)
    }

    /// `file` as it is and as `update` would leave it.
    fn rewrite(
        &self,
        file: String,
        update: impl FnOnce(&str) -> Result<String>,
    ) -> Result<Rewrite> {
        let dir = self.data_dir.as_ref().context("No local data directory")?;
        let before =
            std::fs::read_to_string(dir.join(&file)).with_context(|| format!("read {file}"))?;
        let after = update(&before).with_context(|| format!("edit {file}"))?;
        Ok(Rewrite {
            file,
            before,
            after,
        })
    }

    /// Writes the files that differ, as one step of the game master's history.
    fn save(&mut self, gm: u32, change: Change, mut files: Vec<Rewrite>) -> Result<()> {
        files.retain(|f| f.before != f.after);
        if files.is_empty() {
            return Ok(());
        }
        let dir = self.data_dir.as_ref().context("No local data directory")?;
        for f in &files {
            std::fs::write(dir.join(&f.file), &f.after)
                .with_context(|| format!("write {}", f.file))?;
        }
        // A different editor's changes must never be rolled back with our own.
        let apart = |e: &Edit| {
            e.files
                .iter()
                .all(|old| files.iter().all(|new| new.file != old.file))
        };
        for (&id, player) in &mut self.players {
            if id != gm {
                player.history.undo.retain(apart);
                player.history.redo.retain(apart);
            }
        }
        let history = &mut self.player(gm).history;
        history.redo.clear();
        history.undo.push_back(Edit { files, change });
        if history.undo.len() > 64 {
            history.undo.pop_front();
        }
        Ok(())
    }

    pub(super) fn history(&mut self, gm: u32, redo: bool) -> Result<()> {
        let history = &mut self.players.get_mut(&gm).unwrap().history;
        let edit = if redo {
            history.redo.last().context("Nothing to redo")?
        } else {
            history.undo.back().context("Nothing to undo")?
        };
        let dir = self.data_dir.as_ref().context("No local data directory")?;
        for f in &edit.files {
            ensure!(
                std::fs::read_to_string(dir.join(&f.file))? == f.after,
                "File changed outside the editor"
            );
        }
        for f in &edit.files {
            std::fs::write(dir.join(&f.file), &f.before)?;
        }
        let edit = if redo {
            history.redo.pop()
        } else {
            history.undo.pop_back()
        };
        let mut edit = edit.unwrap();
        for f in &mut edit.files {
            swap(&mut f.before, &mut f.after);
        }
        match &mut edit.change {
            Change::Cells(map, cells) => self.flip_cells(*map, cells),
            Change::Npc(id, saved) => {
                let current = self.npcs.contains_key(id).then(|| self.take_npc(*id));
                let map = saved.as_ref().or(current.as_ref()).unwrap().map;
                if let Some(npc) = saved.take() {
                    let cell = npc.cell;
                    self.add_npc(npc);
                    self.show_npc(*id, cell);
                }
                *saved = current;
                self.tell_editable(map);
            }
            Change::Spawns(spawns) => {
                for (id, saved) in spawns {
                    *saved = self.replace_spawn(*id, saved.take());
                }
            }
            Change::Portals(map, exits) => {
                swap(self.exits.get_mut(map).unwrap(), exits);
                self.set_doors();
                self.tell_portals(*map);
            }
            Change::Revive(map, point) => {
                swap(self.map_revives.get_mut(map).unwrap(), point);
                self.tell_editable(*map);
            }
        }
        let history = &mut self.player(gm).history;
        if redo {
            history.undo.push_back(edit);
        } else {
            history.redo.push(edit);
        }
        Ok(())
    }
}

fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn cell(at: Cell) -> Value {
    Value::Array(Array::from_iter(at.map(i64::from)))
}

fn edit_toml(
    update: impl FnOnce(&mut DocumentMut) -> Result<()>,
) -> impl FnOnce(&str) -> Result<String> {
    |text| {
        let mut doc: DocumentMut = text.parse()?;
        update(&mut doc)?;
        Ok(doc.to_string())
    }
}

/// A language's `npcs.toml` with the line of `old` made `to`'s key and name, added at the end if
/// there was none, or dropped. Only English takes the name: a line translated keeps its own,
/// and one commented out, not translated yet, shows the English.
fn put_name(text: &str, old: &str, to: Option<(&str, &str)>, english: bool) -> String {
    let mut out = String::new();
    let mut to = to.map(|(key, name)| (key, Value::from(name).to_string()));
    let line_of = |line: &str| {
        let (open, rest) = match line.strip_prefix("# ") {
            Some(rest) => (true, rest),
            None => (false, line),
        };
        let said = rest.strip_prefix(old)?.strip_prefix(" = ")?;
        Some((open, said.to_string()))
    };
    for line in text.lines() {
        match line_of(line) {
            None => out.push_str(line),
            Some((open, said)) => {
                let Some((key, name)) = to.take() else {
                    continue;
                };
                let mark = if open { "# " } else { "" };
                let name = if english || open { name } else { said };
                out += &format!("{mark}{key} = {name}");
            }
        }
        out.push('\n');
    }
    if let Some((key, name)) = to {
        let mark = if english { "" } else { "# " };
        out += &format!("{mark}{key} = {name}\n");
    }
    out
}

/// Sets `key` to `value`, keeping the spaces and comment around the old one.
fn set(table: &mut dyn TableLike, key: &str, value: impl Into<Value>) {
    let mut value = value.into();
    match table.get_mut(key).and_then(Item::as_value_mut) {
        Some(old) => {
            *value.decor_mut() = old.decor().clone();
            *old = value;
        }
        None => {
            table.insert(key, Item::Value(value));
        }
    }
}

/// Writes NPC `old_key` as `npc` (renamed if its key differs), or adds it at the end.
fn put_npc(
    doc: &mut DocumentMut,
    old_key: &str,
    npc: &NpcEdit,
    map: MapId,
    at: Cell,
) -> Result<()> {
    let mut table = match doc.remove(old_key) {
        Some(Item::Table(t)) => t,
        Some(_) => anyhow::bail!("[{old_key}] is not a table"),
        None => {
            let mut t = Table::new();
            t.set_position(
                doc.as_table()
                    .iter()
                    .filter_map(|(_, i)| i.as_table()?.position())
                    .max()
                    .map(|p| p + 1),
            );
            t.insert("look", Item::None);
            t.insert("map", toml_edit::value(map.key()));
            t
        }
    };
    set(&mut table, "look", i64::from(npc.look));
    set(&mut table, "at", cell(at));
    set(&mut table, "dir", i64::from(npc.dir % 8));
    match npc.face {
        Some(face) => set(&mut table, "face", i64::from(face)),
        None => {
            table.remove("face");
        }
    }
    doc.insert(&npc.key, Item::Table(table));
    Ok(())
}

/// Gets `table[key][index]` as an inline table, appending a new one when `index == len`.
fn edit_row(
    table: &mut Table,
    key: &str,
    index: usize,
    fill: impl FnOnce(&mut InlineTable),
) -> Result<()> {
    if !table.contains_key(key) {
        let mut list = Array::new();
        list.set_trailing("\n");
        list.set_trailing_comma(true);
        table.insert(key, toml_edit::value(list));
    }
    let list = table
        .get_mut(key)
        .and_then(Item::as_array_mut)
        .with_context(|| format!("{key} is not a list"))?;
    if index == list.len() {
        let mut row = InlineTable::new();
        fill(&mut row);
        row.decor_mut().set_prefix("\n    ");
        list.push_formatted(Value::InlineTable(row));
        list.set_trailing_comma(true);
        return Ok(());
    }
    let row = list
        .get_mut(index)
        .and_then(Value::as_inline_table_mut)
        .with_context(|| format!("no entry {index} in {key}"))?;
    fill(row);
    Ok(())
}

/// Writes the map's `index`th spawn as `area`, or adds it if there are only `index`.
fn put_spawn(doc: &mut DocumentMut, map: &str, index: usize, area: &SpawnArea) -> Result<()> {
    edit_row(doc.as_table_mut(), map, index, |row| {
        set(row, "monster", area.monster.as_str());
        set(row, "at", cell(area.at));
        set(row, "spread", i64::from(area.spread));
        set(row, "amount", i64::from(area.amount));
        set(row, "respawn", i64::from(area.respawn_secs));
        if area.dir.is_multiple_of(8) {
            row.remove("dir");
        } else {
            set(row, "dir", i64::from(area.dir % 8));
        }
        if area.camp.is_empty() {
            row.remove("camp");
        } else {
            set(row, "camp", area.camp.as_str());
        }
    })
}

fn map_table<'a>(doc: &'a mut DocumentMut, map: &str) -> Result<&'a mut Table> {
    doc.get_mut(map)
        .and_then(Item::as_table_mut)
        .with_context(|| format!("no [{map}]"))
}

fn place_inline(map: MapId, at: Cell) -> Value {
    let mut row = InlineTable::new();
    row.insert("map", map.key().into());
    row.insert("at", cell(at));
    Value::InlineTable(row)
}

/// Writes `[map]`'s `index`th portal as `portal`, or adds it if there are only `index`.
fn put_portal(doc: &mut DocumentMut, map: &str, index: usize, portal: &PortalEdit) -> Result<()> {
    edit_row(map_table(doc, map)?, "exits", index, |row| {
        set(row, "at", cell(portal.at));
        set(row, "to", portal.to.key());
        set(row, "land", cell(portal.land));
    })
}

fn remove_portal(doc: &mut DocumentMut, map: &str, index: usize) -> Result<()> {
    let table = map_table(doc, map)?;
    let list = table
        .get_mut("exits")
        .and_then(Item::as_array_mut)
        .with_context(|| format!("no exits on {map}"))?;
    ensure!(index < list.len(), "no portal {index}");
    list.remove(index);
    if list.is_empty() {
        table.remove("exits");
    }
    Ok(())
}

fn put_revive(doc: &mut DocumentMut, map: &str, revive: Option<(MapId, Cell)>) -> Result<()> {
    let table = map_table(doc, map)?;
    match revive {
        Some((to, at)) => set(table, "revive", place_inline(to, at)),
        None => {
            table.remove("revive");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn twin() -> MapId {
        MapId::by_key("twin_city").unwrap()
    }

    #[test]
    fn npc_edits_keep_the_file_as_it_was_around_them() {
        let mut doc: DocumentMut = "# Who.\n\n[a]\nlook = 1 # first\nmap = \"twin_city\"\nat = [1, 2]\ndir = 0\nface = 3\n\n[b]\nlook = 5\n".parse().unwrap();
        let edit = NpcEdit {
            key: "c".into(),
            name: "C".into(),
            look: 7,
            dir: 9,
            face: None,
            shop: false,
        };
        put_npc(&mut doc, "a", &edit, twin(), [5, 6]).unwrap();
        assert_eq!(
            doc.to_string(),
            "# Who.\n\n[c]\nlook = 7 # first\nmap = \"twin_city\"\nat = [5, 6]\ndir = 1\n\n[b]\nlook = 5\n"
        );
        let edit = NpcEdit {
            key: "d".into(),
            name: "D".into(),
            look: 2,
            dir: 3,
            face: Some(4),
            shop: false,
        };
        put_npc(&mut doc, "d", &edit, twin(), [7, 8]).unwrap();
        assert!(doc.to_string().ends_with("[b]\nlook = 5\n\n[d]\nlook = 2\nmap = \"twin_city\"\nat = [7, 8]\ndir = 3\nface = 4\n"), "{doc}");
    }

    #[test]
    fn npc_names_go_to_every_language() {
        let en = "# Who.\na = \"A\"\nab = \"B\"\n";
        let tr = "# a = \"A\"\nab = \"Be\"\n";
        let to = Some(("c", "It \"C\""));
        assert_eq!(
            put_name(en, "a", to, true),
            "# Who.\nc = 'It \"C\"'\nab = \"B\"\n"
        );
        assert_eq!(
            put_name(tr, "a", to, false),
            "# c = 'It \"C\"'\nab = \"Be\"\n"
        );
        let to = Some(("b", "New"));
        assert_eq!(put_name(tr, "ab", to, false), "# a = \"A\"\nb = \"Be\"\n");
        assert_eq!(put_name(tr, "ab", None, false), "# a = \"A\"\n");
        assert_eq!(put_name("", "d", Some(("d", "D")), false), "# d = \"D\"\n");
    }

    #[test]
    fn spawn_edits_keep_the_list_as_it_was_around_them() {
        let mut doc: DocumentMut = "twin_city = [\n    # Near.\n    { monster = \"dummy\", at = [1, 2], spread = 0, amount = 1, respawn = 3 },\n]\n".parse().unwrap();
        let area = SpawnArea {
            monster: "pheasant".into(),
            at: [3, 4],
            dir: 0,
            spread: 5,
            amount: 6,
            respawn_secs: 7,
            camp: String::new(),
        };
        put_spawn(&mut doc, "twin_city", 0, &area).unwrap();
        put_spawn(&mut doc, "twin_city", 1, &area).unwrap();
        put_spawn(&mut doc, "market", 0, &area).unwrap();
        let guard = SpawnArea {
            dir: 3,
            ..area.clone()
        };
        let mut post: DocumentMut = "market = []".parse().unwrap();
        put_spawn(&mut post, "market", 0, &guard).unwrap();
        assert!(post.to_string().contains("dir = 3"));
        put_spawn(&mut post, "market", 0, &area).unwrap();
        assert!(!post.to_string().contains("dir"));
        let row = "{ monster = \"pheasant\", at = [3, 4], spread = 5, amount = 6, respawn = 7 }";
        assert_eq!(
            doc.to_string(),
            format!(
                "twin_city = [\n    # Near.\n    {row},\n    {row},\n]\nmarket = [\n    {row},\n]\n"
            )
        );
    }

    #[test]
    fn portal_and_map_point_edits_keep_maps_toml_tidy() {
        let mut doc: DocumentMut = "\
# Start.
start = { map = \"twin_city\", at = [300, 278] }

[twin_city]
art = \"n-newplain\" # the plain
revive = { map = \"twin_city\", at = [430, 380] }
exits = [
    # Job center.
    { at = [273, 287], to = \"job_center\", land = [51, 70] },
]

[market]
art = \"street\"
"
        .parse()
        .unwrap();
        let market = MapId::by_key("market").unwrap();
        let p0 = PortalEdit {
            at: [10, 20],
            to: market,
            land: [30, 40],
        };
        put_portal(&mut doc, "twin_city", 0, &p0).unwrap();
        put_portal(&mut doc, "twin_city", 1, &p0).unwrap();
        put_portal(&mut doc, "market", 0, &p0).unwrap();
        remove_portal(&mut doc, "market", 0).unwrap();
        put_revive(&mut doc, "twin_city", None).unwrap();

        let out = doc.to_string();
        assert!(out.contains("# Job center."), "{out}");
        assert!(!out.contains("revive ="), "{out}");
        assert!(!out.contains("art = \"street\"\nexits"), "{out}");
    }
}
