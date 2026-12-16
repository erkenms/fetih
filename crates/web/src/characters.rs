use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};

use anyhow::Result;
use base64::{Engine, engine::general_purpose::STANDARD};
use client::profile::{self, Character, Renderer};
use minijinja::{Value, context};
use net::Role;
use rusqlite::{Connection, OptionalExtension, params};

use crate::{Reply, Response, header};

const RANKED: &str = "WITH ranked AS (
    SELECT h.name,h.profession,h.level,
           row_number() OVER (ORDER BY h.level DESC,h.exp DESC,h.name) AS place
    FROM hero h JOIN account a ON h.account=a.id WHERE a.role BETWEEN ?1 AND ?2
)";

fn profession(id: u8) -> &'static str {
    data::get().profession(id).map_or("", |p| &p.name)
}

pub fn portrait() -> Result<Reply> {
    static FACE: OnceLock<Vec<u8>> = OnceLock::new();
    if FACE.get().is_none() {
        let _ = FACE.set(profile::portrait()?);
    }
    Ok(Response::from_data(FACE.get().unwrap().clone())
        .with_header(header("Content-Type", "image/png"))
        .with_header(header("Cache-Control", "public, max-age=3600")))
}

#[derive(Default)]
pub struct Profiles {
    renderer: Option<Renderer>,
    cache: VecDeque<(Character, Value)>,
}

impl Profiles {
    fn sheet(&mut self, ch: Character) -> Result<Value> {
        if let Some((_, sheet)) = self.cache.iter().find(|(key, _)| key == &ch) {
            return Ok(sheet.clone());
        }
        if self.renderer.is_none() {
            self.renderer = Some(Renderer::new()?);
        }
        let sheet = self.renderer.as_mut().unwrap().render(&ch)?;
        let tips = sheet.tips.into_iter().map(|t| context! {
            name => t.name, rect => t.rect, size => t.size, image => STANDARD.encode(t.image),
        }).collect::<Vec<_>>();
        let value = context! {size => sheet.size, image => STANDARD.encode(sheet.image), tips};
        if self.cache.len() >= 32 {
            self.cache.pop_front();
        }
        self.cache.push_back((ch, value.clone()));
        Ok(value)
    }
}

pub fn profile(c: &Connection, slug: &str, profiles: &Mutex<Profiles>) -> Result<Option<Value>> {
    let Ok(name) = percent_encoding::percent_decode_str(slug).decode_utf8() else {
        return Ok(None);
    };
    let tx = c.unchecked_transaction()?;
    let Some((name, place, mut ch)) = tx
        .query_row(
            &format!(
                "{RANKED}
        SELECT h.name,r.place,h.profession,h.level,h.subclasses,h.alt_on
        FROM hero h LEFT JOIN ranked r ON r.name=h.name
        WHERE h.name=?3"
            ),
            params![
                Role::Player.number(),
                Role::Moderator.number(),
                name.as_ref()
            ],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<usize>>(1)?,
                    Character {
                        profession: row.get(2)?,
                        level: row.get(3)?,
                        subclasses: store::subclasses(&row.get::<_, String>(4)?, 0),
                        alt_on: row.get(5)?,
                        worn: vec![None; net::WORN_SLOTS],
                        alt: vec![None; net::WORN_SLOTS],
                    },
                ))
            },
        )
        .optional()?
    else {
        return Ok(None);
    };
    {
        let mut stmt = tx.prepare("SELECT slot,type,amount FROM item WHERE hero=? AND worn=1")?;
        let mut rows = stmt.query([&name])?;
        while let Some(row) = rows.next()? {
            let slot: usize = row.get(0)?;
            if let Some(dest) = ch.worn.iter_mut().chain(&mut ch.alt).nth(slot) {
                *dest = Some([store::item_id(row.get(1)?), row.get(2)?]);
            }
        }
    }
    tx.commit()?;
    let level = ch.level;
    let profession = profession(ch.profession);
    let sheet = profiles
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .sheet(ch)?;
    Ok(Some(context! {name, place, profession, level, sheet}))
}
