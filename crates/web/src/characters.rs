use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::Result;
use data::Data;
use minijinja::{Value, context};
use net::{Character, Role};
use rules::hero::Look;
use rusqlite::{Connection, OptionalExtension, params};

/// Heroes by level, or those who won a floor by the highest, the first there first.
fn ranked(by_tower: bool) -> String {
    let (order, only) = match by_tower {
        true => ("h.tower DESC,h.tower_at,h.name", "AND h.tower>0"),
        false => ("h.level DESC,h.exp DESC,h.name", ""),
    };
    format!(
        "WITH ranked AS (
    SELECT h.name,h.profession,h.level,h.body,h.face,h.tower,
           row_number() OVER (ORDER BY {order}) AS place
    FROM hero h JOIN account a ON h.account=a.id WHERE a.role>?1 {only}
)"
    )
}

/// A hero's line in the rankings.
pub struct Ranked {
    name: String,
    profession: u8,
    level: u32,
    place: usize,
    face: u16,
    floor: u32,
}

/// Everybody in the rankings, the first first.
pub fn everybody(c: &Connection, by_tower: bool) -> Result<Vec<Ranked>> {
    let mut stmt = c.prepare(&format!(
        "{} SELECT name,profession,level,place,body,face,tower FROM ranked ORDER BY place",
        ranked(by_tower)
    ))?;
    let rows = stmt.query_map(params![Role::Banned.number()], |row| {
        Ok(Ranked {
            name: row.get(0)?,
            profession: row.get(1)?,
            level: row.get(2)?,
            place: row.get(3)?,
            face: Look::resolved_face(row.get(4)?, row.get(5)?),
            floor: row.get(6)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn profession(data: &Data, id: u8) -> &str {
    data.profession(id).map_or("", |p| &p.name)
}

/// The rankings that `query` asks for, out of what `all` gives by level or by tower.
pub fn rankings(
    data: &Data,
    query: &str,
    all: impl FnOnce(bool) -> Result<Arc<Vec<Ranked>>>,
) -> Result<Value> {
    const PAGE: usize = 20;
    let fields = form_urlencoded::parse(query.as_bytes()).collect::<BTreeMap<_, _>>();
    let get = |key: &str| fields.get(key).map_or("", |v| v.as_ref());
    let search = get("search").trim();
    let needle = store::fold(search);
    let class = get("class");
    let by_tower = get("by") == "tower";
    let page = get("page").parse::<usize>().unwrap_or(1).max(1);
    let start = (page - 1).saturating_mul(PAGE);
    let mut classes = BTreeMap::new();
    for p in data.professions() {
        let cl = data.class(p.id);
        classes.insert(&cl.name, &cl.key);
    }
    let mut ranks = Vec::new();
    let mut count = 0;
    let heroes = all(by_tower)?;
    for hero in heroes.iter() {
        if !class.is_empty() && data.class(hero.profession).key != class {
            continue;
        }
        if !needle.is_empty() && !store::fold(&hero.name).contains(&needle) {
            continue;
        }
        if count >= start && ranks.len() < PAGE {
            ranks.push(context! {
                name => hero.name, profession => profession(data, hero.profession),
                level => hero.level, place => hero.place, face => hero.face, floor => hero.floor,
            });
        }
        count += 1;
    }
    let filters = |by_tower: bool, n: usize| {
        let mut link = form_urlencoded::Serializer::new(String::new());
        if by_tower {
            link.append_pair("by", "tower");
        }
        link.append_pair("search", search)
            .append_pair("class", class)
            .append_pair("page", &n.to_string())
            .finish()
    };
    let link = |n| format!("/rankings?{}", filters(by_tower, n));
    // Each order keeps what was searched.
    let order = |tower| match (search.is_empty() && class.is_empty(), tower) {
        (true, false) => "/rankings".to_string(),
        (true, true) => "/rankings?by=tower".to_string(),
        _ => format!("/rankings?{}", filters(tower, 1)),
    };
    Ok(context! {
        classes, class, search, by_tower, ranks, count, page,
        filters => (page > 1 || by_tower || !search.is_empty() || !class.is_empty()).then(|| filters(by_tower, page)),
        pages => count.div_ceil(PAGE),
        by_level => order(false), tower => order(true),
        prev => link(page - 1), next => link(page.saturating_add(1)),
    })
}

/// An account's heroes, the highest first.
pub fn of_account(c: &Connection, data: &Data, account: i64) -> Result<Vec<Value>> {
    let mut stmt = c.prepare(
        "SELECT name,profession,level,body,face FROM hero WHERE account=? ORDER BY level DESC,name",
    )?;
    let rows = stmt.query_map([account], |row| {
        Ok(context! {
            name => row.get::<_, String>(0)?,
            profession => profession(data, row.get(1)?),
            level => row.get::<_, u32>(2)?,
            face => Look::resolved_face(row.get(3)?, row.get(4)?),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn profile(c: &Connection, data: &Data, slug: &str) -> Result<Option<Value>> {
    let Ok(name) = percent_encoding::percent_decode_str(slug).decode_utf8() else {
        return Ok(None);
    };
    let tx = c.unchecked_transaction()?;
    let Some((name, place, mut ch, face)) = tx
        .query_row(
            &format!(
                "{}
        SELECT h.name,r.place,h.profession,h.level,h.subclasses,h.alt_on,h.body,h.face,h.hair,h.tree,h.tower,h.outfit
        FROM hero h LEFT JOIN ranked r ON r.name=h.name
        WHERE h.name=?2",
                ranked(false)
            ),
            params![
                Role::Banned.number(),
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
                        tree: store::tree(&row.get::<_, String>(9)?).joined(row.get(2)?, row.get(3)?),
                        tower: net::Tower {
                            won: row.get(10)?,
                            ..Default::default()
                        },
                        alt_on: row.get(5)?,
                        worn: vec![None; net::WORN_SLOTS],
                        alt: vec![None; net::WORN_SLOTS],
                        outfit: store::outfit(&row.get::<_, String>(11)?),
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
    let profession = profession(data, ch.profession);
    let sheet = Value::from_serialize(&ch);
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
        let board = rankings(data::get(), "search=ipek&class=trojan", |tower| {
            Ok(Arc::new(everybody(&c, tower)?))
        })?;
        assert_eq!(board.get_attr("count")?, Value::from(1));
        let first = board.get_attr("ranks")?.get_item_by_index(0)?;
        assert_eq!(first.get_attr("place")?, Value::from(3));
        let hero = profile(&c, data::get(), "%C4%B0pek")?.unwrap();
        let worn = hero.get_attr("sheet")?.get_attr("worn")?;
        assert_eq!(
            worn.get_item_by_index(0)?,
            Value::from_serialize([151269, 1, 0])
        );
        assert!(worn.get_item_by_index(1)?.is_none());
        assert_eq!(hero.get_attr("place")?, Value::from(3));
        assert!(profile(&c, data::get(), "missing")?.is_none());
        Ok(())
    }
}
