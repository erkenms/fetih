//! A game master's world edits: made at once, and written into `data/` (comments
//! and order kept) to be committed.

use std::path::Path;

use anyhow::{Context, Result, ensure};
use glam::IVec2;
use net::{Cell, Down, MapId, NpcEdit, PortalEdit, SpawnArea};
use toml_edit::{Array, DocumentMut, InlineTable, Item, Table, TableLike, Value};

use super::{Spawn, VIEW, World, far};
use crate::npc::{Npc, Reply, TALK_REACH};

impl World {
    pub(super) fn set_blocked(
        &mut self,
        gm: u32,
        map: MapId,
        at: Cell,
        blocked: bool,
    ) -> Result<()> {
        ensure!(self.players[&gm].hero.map == map, "map changed");
        let grid = self.map(map).context("missing map")?;
        let i = grid.at(IVec2::from_array(at)).context("outside map")?;
        if grid.blocked[i] == blocked {
            return Ok(());
        }
        ensure!(
            !blocked || (self.world_start.map, self.world_start.at) != (map, at),
            "Move the start first"
        );
        ensure!(
            !blocked
                || !self
                    .map_revives
                    .values()
                    .flatten()
                    .any(|p| (p.map, p.at) == (map, at)),
            "Move the revive point first"
        );
        ensure!(self.data_dir.is_some(), "No local data directory");
        let mut changes = self.cells[&map].clone();
        // A second change restores the original map tile.
        if changes.remove(&at).is_none() {
            changes.insert(at, blocked);
        }
        self.write("maps.toml", |doc| {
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
        self.cells.insert(map, changes);
        let grid = self.maps.get_mut(&map).unwrap().as_mut().unwrap();
        grid.blocked[i] = blocked;
        grid.rebuild_regions();
        for p in self.players.values() {
            p.tell(Down::Cells {
                map,
                changes: vec![(at, blocked)],
            });
        }
        Ok(())
    }

    pub(super) fn place_npc(&mut self, gm: u32, id: u32, edit: NpcEdit, cell: Cell) -> Result<()> {
        let map = self.players[&gm].hero.map;
        let npc = self
            .npcs
            .get(&id)
            .filter(|n| n.map == map)
            .context("no such NPC here")?;
        let (old_key, from, shop) = (npc.key.clone(), npc.cell, !npc.shop.is_empty());
        ensure!(
            valid_key(&edit.key),
            "a key is lowercase letters, digits and _"
        );
        ensure!(
            edit.key == old_key || self.npcs.values().all(|n| n.key != edit.key),
            "{} is taken",
            edit.key
        );
        ensure!(!edit.name.trim().is_empty(), "a name is needed");
        ensure!(!(shop && edit.face.is_some()), "shops have no face");
        let to = IVec2::from_array(cell);
        self.map(map)
            .and_then(|m| m.at(to))
            .context("outside map")?;
        self.write("npcs.toml", |doc| put_npc(doc, &old_key, &edit, map, cell))?;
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
            if p.talking_npc == Some(id) && (p.hero.map != map || far(p.cell(), to) > TALK_REACH) {
                Self::close_npc(&self.npcs, p);
            }
        }
        self.show_npc(id, from);
        self.tell_editable(map);
        Ok(())
    }

    pub(super) fn add_editor_npc(&mut self, gm: u32, cell: Cell) -> Result<()> {
        let map = self.players[&gm].hero.map;
        self.map(map)
            .and_then(|m| m.at(IVec2::from_array(cell)))
            .context("outside map")?;
        let key = (1..)
            .map(|n| format!("{}_npc_{n}", map.key()))
            .find(|k| self.npcs.values().all(|n| &n.key != k))
            .unwrap();
        let edit = NpcEdit {
            key: key.clone(),
            name: "NPC".into(),
            look: 1,
            dir: 0,
            face: None,
            shop: false,
        };
        self.write("npcs.toml", |doc| put_npc(doc, &key, &edit, map, cell))?;
        let id = self.npcs.keys().max().map_or(1, |id| id + 1);
        let mut npc = Npc::new(
            id,
            edit.name,
            edit.look,
            edit.dir,
            map,
            IVec2::from_array(cell),
            |_, _, _| Reply::Close,
        );
        npc.key = key;
        let at = npc.cell;
        self.add_npc(npc);
        self.show_npc(id, at);
        self.tell_editable(map);
        Ok(())
    }

    pub(super) fn remove_npc(&mut self, gm: u32, id: u32) -> Result<()> {
        let map = self.players[&gm].hero.map;
        let key = self
            .npcs
            .get(&id)
            .filter(|n| n.map == map)
            .context("no such NPC here")?
            .key
            .clone();
        self.write("npcs.toml", |doc| {
            doc.remove(&key).with_context(|| format!("no [{key}]"))?;
            Ok(())
        })?;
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
        self.tell_editable(map);
        Ok(())
    }

    /// Shows NPC `id`, maybe changed or moved from `from`, to everyone who sees it now, and
    /// hides it from those who no longer do.
    fn show_npc(&mut self, id: u32, from: IVec2) {
        let npc = &self.npcs[&id];
        let near: std::collections::HashSet<u32> = self
            .player_blocks
            .near(npc.map, from, VIEW)
            .chain(self.player_blocks.near(npc.map, npc.cell, VIEW))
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
        ensure!(
            self.kinds.contains_key(&area.monster),
            "no monster {}",
            area.monster
        );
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
        self.write("spawns.toml", |doc| {
            put_spawn(doc, map.key(), spawn.1, &area)
        })?;
        let new = Spawn {
            map,
            at: IVec2::from_array(area.at),
            spread: area.spread,
            amount: area.amount,
            respawn_ms: f64::from(area.respawn_secs) * 1000.0,
            kind: area.monster,
            toml: Some(spawn.1),
            once: false,
        };
        if spawn.0 == self.spawns.len() {
            self.spawns.push(new);
        } else {
            self.spawns[spawn.0] = new;
        }
        self.restock(spawn.0);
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
        self.write("spawns.toml", |doc| {
            let list = doc
                .get_mut(map.key())
                .and_then(Item::as_array_mut)
                .context("no spawns for the map")?;
            ensure!(index < list.len(), "no spawn {index}");
            list.remove(index);
            Ok(())
        })?;
        for s in self.spawns.iter_mut().filter(|s| s.map == map) {
            s.toml = s.toml.and_then(|i| match i.cmp(&index) {
                std::cmp::Ordering::Less => Some(i),
                std::cmp::Ordering::Equal => None,
                std::cmp::Ordering::Greater => Some(i - 1),
            });
        }
        self.spawns[id as usize].amount = 0;
        self.restock(id as usize);
        self.tell_editable(map);
        Ok(())
    }

    pub(super) fn spawn_monster(&mut self, gm: u32, monster: String, cell: Cell) -> Result<()> {
        let map = self.players[&gm].hero.map;
        ensure!(self.kinds.contains_key(&monster), "no monster {monster}");
        ensure!(self.walkable(map, IVec2::from_array(cell)), "not walkable");
        let spawn = Spawn {
            map,
            at: IVec2::from_array(cell),
            spread: 0,
            amount: 1,
            respawn_ms: 5000.0,
            kind: monster,
            toml: None,
            once: true,
        };
        self.spawns.push(spawn);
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
        let index = match id {
            Some(id) => {
                let i = id as usize;
                ensure!(i < len, "no such portal here");
                i
            }
            None => len,
        };
        self.write("maps.toml", |doc| put_portal(doc, map.key(), index, &edit))?;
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
        self.tell_portals(map);
        self.tell_editable(map);
        Ok(())
    }

    pub(super) fn remove_portal(&mut self, gm: u32, id: u32) -> Result<()> {
        let map = self.players[&gm].hero.map;
        let index = id as usize;
        let len = self.exits.get(&map).map_or(0, Vec::len);
        ensure!(index < len, "no such portal here");
        self.write("maps.toml", |doc| remove_portal(doc, map.key(), index))?;
        self.exits.get_mut(&map).unwrap().remove(index);
        self.tell_portals(map);
        self.tell_editable(map);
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
        self.write("maps.toml", |doc| put_revive(doc, map.key(), revive))?;
        self.map_revives
            .insert(map, revive.map(|(map, at)| data::Place { map, at }));
        self.tell_editable(map);
        Ok(())
    }

    pub(super) fn set_start(&mut self, map: MapId, at: Cell) -> Result<()> {
        ensure!(self.walkable(map, IVec2::from_array(at)), "not walkable");
        self.write("maps.toml", |doc| {
            set(doc.as_table_mut(), "start", place_inline(map, at));
            Ok(())
        })?;
        self.world_start = data::Place { map, at };
        let maps: std::collections::HashSet<MapId> = self
            .players
            .values()
            .filter(|p| p.hero.role.commands())
            .map(|p| p.hero.map)
            .collect();
        for m in maps {
            self.tell_editable(m);
        }
        Ok(())
    }

    pub(super) fn remove_monster(&mut self, id: u32) {
        let m = self.monsters.remove(&id).unwrap();
        self.monster_blocks.remove(id, m.map, m.cell);
        for p in self.players.values_mut() {
            if p.monsters.remove(&id) {
                p.tell(Down::MonsterGone(id));
            }
        }
    }

    /// Takes away spawn `spawn`'s monsters and, if its map is loaded, puts its amount back.
    fn restock(&mut self, spawn: usize) {
        let gone: Vec<u32> = self
            .monsters
            .iter()
            .filter(|(_, m)| m.spawn == spawn)
            .map(|(&id, _)| id)
            .collect();
        for id in gone {
            self.remove_monster(id);
        }
        if self
            .maps
            .get(&self.spawns[spawn].map)
            .is_some_and(Option::is_some)
        {
            let now = self.now();
            for _ in 0..self.spawns[spawn].amount {
                self.add_monster(spawn, now);
            }
            let watchers: Vec<u32> = self
                .players
                .iter()
                .filter(|(_, p)| p.hero.map == self.spawns[spawn].map)
                .map(|(&id, _)| id)
                .collect();
            for id in watchers {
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

    fn tell_portals(&self, map: MapId) {
        let msg = Down::Portals(self.portals(map));
        for p in self.players.values().filter(|p| p.hero.map == map) {
            p.tell(msg.clone());
        }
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
                    monster: s.kind.clone(),
                    at: s.at.to_array(),
                    spread: s.spread,
                    amount: s.amount,
                    respawn_secs: (s.respawn_ms / 1000.0).round() as u32,
                };
                (i as u32, area)
            })
            .collect();
        let portals = self
            .portals(map)
            .into_iter()
            .enumerate()
            .map(|(i, p)| (i as u32, p))
            .collect();
        let revive = self
            .map_revives
            .get(&map)
            .copied()
            .flatten()
            .map(|p| (p.map, p.at));
        let start = (self.world_start.map, self.world_start.at);
        Down::Editable {
            npcs,
            spawns,
            portals,
            revive,
            start,
        }
    }

    fn tell_editable(&self, map: MapId) {
        let mut gms = self
            .players
            .values()
            .filter(|p| p.hero.map == map && p.hero.role.commands())
            .peekable();
        if gms.peek().is_none() {
            return;
        }
        let msg = self.editable(map);
        for p in gms {
            p.tell(msg.clone());
        }
    }

    /// Changes `data/<file>`; without a data folder (in tests), changes only the world.
    fn write(&self, file: &str, change: impl FnOnce(&mut DocumentMut) -> Result<()>) -> Result<()> {
        let Some(dir) = &self.data_dir else {
            return Ok(());
        };
        edit_file(&dir.join(file), change)
    }
}

fn edit_file(path: &Path, change: impl FnOnce(&mut DocumentMut) -> Result<()>) -> Result<()> {
    let text = std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    let mut doc: DocumentMut = text
        .parse()
        .with_context(|| format!("parse {}", path.display()))?;
    change(&mut doc)?;
    std::fs::write(path, doc.to_string()).with_context(|| format!("write {}", path.display()))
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
            t.insert("name", Item::None);
            t.insert("look", Item::None);
            t.insert("map", toml_edit::value(map.key()));
            t
        }
    };
    set(&mut table, "name", npc.name.trim());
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
        let mut doc: DocumentMut = "# Who.\n\n[a]\nname = \"A\" # first\nlook = 1\nmap = \"twin_city\"\nat = [1, 2]\ndir = 0\nface = 3\n\n[b]\nname = \"B\"\n".parse().unwrap();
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
            "# Who.\n\n[c]\nname = \"C\" # first\nlook = 7\nmap = \"twin_city\"\nat = [5, 6]\ndir = 1\n\n[b]\nname = \"B\"\n"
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
        assert!(doc.to_string().ends_with("[b]\nname = \"B\"\n\n[d]\nname = \"D\"\nlook = 2\nmap = \"twin_city\"\nat = [7, 8]\ndir = 3\nface = 4\n"), "{doc}");
    }

    #[test]
    fn spawn_edits_keep_the_list_as_it_was_around_them() {
        let mut doc: DocumentMut = "twin_city = [\n    # Near.\n    { monster = \"stake\", at = [1, 2], spread = 0, amount = 1, respawn = 3 },\n]\n".parse().unwrap();
        let area = SpawnArea {
            monster: "pheasant".into(),
            at: [3, 4],
            spread: 5,
            amount: 6,
            respawn_secs: 7,
        };
        put_spawn(&mut doc, "twin_city", 0, &area).unwrap();
        put_spawn(&mut doc, "twin_city", 1, &area).unwrap();
        put_spawn(&mut doc, "market", 0, &area).unwrap();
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
name = \"İkiz Şehir\" # Twin City
art = \"n-newplain\"
revive = { map = \"twin_city\", at = [430, 380] }
exits = [
    # Job center.
    { at = [273, 287], to = \"job_center\", land = [51, 70] },
]

[market]
name = \"Market\"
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
        set(doc.as_table_mut(), "start", place_inline(market, [50, 60]));

        let out = doc.to_string();
        assert!(
            out.contains("start = { map = \"market\", at = [50, 60] }"),
            "{out}"
        );
        assert!(out.contains("# Job center."), "{out}");
        assert!(!out.contains("revive ="), "{out}");
        assert!(!out.contains("art = \"street\"\nexits"), "{out}");
    }
}
