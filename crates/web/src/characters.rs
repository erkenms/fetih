use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;

use anyhow::Result;
use base64::{Engine, engine::general_purpose::STANDARD};
use client::profile::{self, Character, Renderer};
use minijinja::{Value, context};
use net::Role;
use rules::hero::Look;
use rusqlite::{Connection, OptionalExtension, params};

use crate::{Reply, Response, header};

const RANKED: &str = "WITH ranked AS (
    SELECT h.name,h.profession,h.level,h.body,h.face,
           row_number() OVER (ORDER BY h.level DESC,h.exp DESC,h.name) AS place
    FROM hero h JOIN account a ON h.account=a.id WHERE a.role BETWEEN ?1 AND ?2
)";

fn profession(id: u8) -> &'static str {
    data::get().profession(id).map_or("", |p| &p.name)
}

fn fold(name: &str) -> String {
    name.replace('İ', "i").replace('I', "ı").to_lowercase()
}

pub fn rankings(c: &Connection, query: &str) -> Result<Value> {
    const PAGE: usize = 20;
    let fields = form_urlencoded::parse(query.as_bytes()).collect::<BTreeMap<_, _>>();
    let get = |key: &str| fields.get(key).map_or("", |v| v.as_ref());
    let search = get("ara").trim();
    let needle = fold(search);
    let class = get("sinif");
    let page = get("sayfa").parse::<usize>().unwrap_or(1).max(1);
    let start = (page - 1).saturating_mul(PAGE);
    let mut classes = BTreeMap::new();
    for p in data::get().professions() {
        let cl = data::get().class(p.id);
        classes.insert(&cl.name, &cl.key);
    }
    let mut ranks = Vec::new();
    let mut count = 0;
    let mut stmt = c.prepare(&format!(
        "{RANKED} SELECT name,profession,level,place,body,face FROM ranked ORDER BY place"
    ))?;
    let mut rows = stmt.query(params![Role::Player.number(), Role::Moderator.number()])?;
    while let Some(row) = rows.next()? {
        let id = row.get(1)?;
        if !class.is_empty() && data::get().class(id).key != class {
            continue;
        }
        let name: String = row.get(0)?;
        if !needle.is_empty() && !fold(&name).contains(&needle) {
            continue;
        }
        if count >= start && ranks.len() < PAGE {
            ranks.push(context! {
                name, profession => profession(id),
                level => row.get::<_, u32>(2)?,
                place => row.get::<_, usize>(3)?,
                face => Look::resolved_face(row.get(4)?, row.get(5)?),
            });
        }
        count += 1;
    }
    let link = |n: usize| {
        format!(
            "/siralamalar?{}",
            form_urlencoded::Serializer::new(String::new())
                .append_pair("ara", search)
                .append_pair("sinif", class)
                .append_pair("sayfa", &n.to_string())
                .finish()
        )
    };
    Ok(context! {
        classes, class, search, ranks, count, page,
        pages => count.div_ceil(PAGE),
        prev => link(page - 1), next => link(page.saturating_add(1)),
    })
}

/// The picture of face `id`, if there is one.
pub fn portrait(id: u16) -> Result<Option<Reply>> {
    static FACES: Mutex<BTreeMap<u16, Vec<u8>>> = Mutex::new(BTreeMap::new());
    let mut faces = FACES.lock().unwrap_or_else(|e| e.into_inner());
    let face = match faces.entry(id) {
        Entry::Occupied(face) => face.into_mut(),
        Entry::Vacant(none) => match profile::portrait(id)? {
            Some(face) => none.insert(face),
            None => return Ok(None),
        },
    };
    Ok(Some(
        Response::from_data(face.clone())
            .with_header(header("Content-Type", "image/png"))
            .with_header(header("Cache-Control", "public, max-age=3600")),
    ))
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
        let figure = context! {
            rect => sheet.figure.rect, image => STANDARD.encode(sheet.figure.image),
            json => sheet.figure.json,
        };
        let value =
            context! {size => sheet.size, image => STANDARD.encode(sheet.image), figure, tips};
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
    let Some((name, place, mut ch, face)) = tx
        .query_row(
            &format!(
                "{RANKED}
        SELECT h.name,r.place,h.profession,h.level,h.subclasses,h.alt_on,h.body,h.face,h.hair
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
                        body: row.get(6)?,
                        hair: row.get(8)?,
                        level: row.get(3)?,
                        subclasses: store::subclasses(&row.get::<_, String>(4)?, 0),
                        alt_on: row.get(5)?,
                        worn: vec![None; net::WORN_SLOTS],
                        alt: vec![None; net::WORN_SLOTS],
                    },
                    Look::resolved_face(row.get(6)?, row.get(7)?),
                ))
            },
        )
        .optional()?
    else {
        return Ok(None);
    };
    {
        let mut stmt =
            tx.prepare("SELECT slot,type,amount,bless FROM item WHERE hero=? AND worn=1")?;
        let mut rows = stmt.query([&name])?;
        while let Some(row) = rows.next()? {
            let slot: usize = row.get(0)?;
            if let Some(dest) = ch.worn.iter_mut().chain(&mut ch.alt).nth(slot) {
                *dest = Some([store::item_id(row.get(1)?), row.get(2)?, row.get(3)?]);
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
    Ok(Some(context! {name, place, profession, level, face, sheet}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_keep_global_places_and_profiles_only_load_equipment() -> Result<()> {
        let c = store::open(std::path::Path::new(":memory:"))?;
        c.execute_batch(
            "INSERT INTO account(id,email,password,role) VALUES
            (1,'a','',1),(2,'b','',4),(3,'c','',0);
            INSERT INTO hero(name,account,profession,level,exp,map,x,y,hp,mp) VALUES
            ('GM',2,15,139,0,'',0,0,0,0),('Banned',3,15,138,0,'',0,0,0,0),
            ('Ada',1,25,90,2,'',0,0,0,0),('İpek',1,15,90,1,'',0,0,0,0);
            INSERT INTO item(hero,worn,slot,type,amount) VALUES
            ('İpek',0,0,42,1),('İpek',1,0,151269,1);",
        )?;
        let board = rankings(&c, "ara=ipek&sinif=trojan")?;
        assert_eq!(board.get_attr("count")?, Value::from(1));
        let first = board.get_attr("ranks")?.get_item_by_index(0)?;
        assert_eq!(first.get_attr("place")?, Value::from(2));
        let mut worn = vec![None; net::WORN_SLOTS];
        worn[0] = Some([151269, 1, 0]);
        let ch = Character {
            profession: 15,
            body: 3,
            hair: 0,
            level: 90,
            subclasses: Default::default(),
            worn,
            alt: vec![None; net::WORN_SLOTS],
            alt_on: false,
        };
        let profiles = Mutex::new(Profiles {
            renderer: None,
            cache: VecDeque::from([(ch, Value::from("cached"))]),
        });
        let hero = profile(&c, "%C4%B0pek", &profiles)?.unwrap();
        assert_eq!(hero.get_attr("sheet")?, Value::from("cached"));
        assert_eq!(hero.get_attr("place")?, Value::from(2));
        assert!(profile(&c, "missing", &profiles)?.is_none());
        Ok(())
    }
}
