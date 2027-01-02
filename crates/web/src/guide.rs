use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result};
use data::Lang;
use minijinja::{Value, context};
use pulldown_cmark::{Event, HeadingLevel, LinkType, Options, Parser, Tag, TagEnd, html};

use crate::Words;
use crate::lists::{Lists, Page};

const SOURCE: &str = "https://github.com/erkenms/fetih/blob/main/design/";

/// The pages of `design/` in the order of the guide, each with its icon, under the website's
/// word for each part.
const PARTS: [(&str, &[(&str, &str)]); 5] = [
    (
        "guide_game",
        &[
            ("game", "history"),
            ("systems/hero", "tab_status_on"),
            ("systems/avatars", "face/134"),
            ("systems/growth", "round_up"),
        ],
    ),
    (
        "guide_classes",
        &[
            ("classes/README", "tab_subclass_on"),
            ("classes/trojan", "kind/blade"),
            ("classes/warrior", "kind/glaive"),
            ("classes/archer", "kind/bow"),
            ("classes/ninja", "kind/katana"),
            ("classes/monk", "kind/prayer_beads"),
            ("classes/pirate", "kind/pistol"),
            ("classes/taoist", "kind/backsword"),
        ],
    ),
    (
        "guide_fighting",
        &[
            ("systems/fighting", "menu_peace"),
            ("systems/monsters", "blacklist"),
            ("systems/pk", "menu_pk"),
            ("systems/arena", "menu_arena"),
            ("systems/limits", "view"),
            ("systems/controller", "run"),
        ],
    ),
    (
        "guide_goods",
        &[
            ("systems/gear", "tab_equipment_on"),
            ("systems/loot", "menu_items"),
            ("systems/shops", "silver"),
            ("systems/trade", "menu_trade"),
        ],
    ),
    (
        "guide_world",
        &[
            ("systems/camps", "menu_quest"),
            ("systems/tower", "node_orb_01"),
            ("systems/steeds", "icon_skill7001"),
            ("systems/friends", "menu_social"),
            ("systems/sides", "menu_team"),
            ("systems/sounds", "login_sound_3"),
        ],
    ),
];

/// The parts that `lists` alone fills, after those of `PARTS`.
const LISTED: [&str; 3] = ["guide_weapons", "guide_armor", "guide_items"];

/// The guide in one language.
#[derive(Default)]
pub struct Guide {
    pub parts: Value,
    pages: HashMap<String, Value>,
}

/// Where a name in the text leads, and its picture.
type Names = HashMap<String, (String, String)>;

impl Guide {
    /// Reads `design`, whose Turkish is in its folder `tr`, and adds the lists of the game's data.
    pub fn read(design: &Path, lang: Lang, words: &Words) -> Result<Self> {
        let before = data::lang();
        data::set_lang(lang);
        let guide = Self::read_in(design, lang, words);
        data::set_lang(before);
        guide
    }

    fn read_in(design: &Path, lang: Lang, words: &Words) -> Result<Self> {
        let root = match lang {
            Lang::En => design.to_path_buf(),
            Lang::Tr => design.join("tr"),
        };
        let data = data::of(lang);
        let lists = Lists::new(data, words);
        let mut names: Names = lists.item_names();
        let mut texts = HashMap::new();
        let mut titles = HashMap::new();
        for (file, _) in PARTS.iter().flat_map(|(_, files)| files.iter().copied()) {
            let path = root.join(format!("{file}.md"));
            let name = || path.display().to_string();
            let text = std::fs::read_to_string(&path).with_context(name)?;
            let (title, body) = text
                .strip_prefix("# ")
                .and_then(|text| text.split_once('\n'))
                .with_context(|| format!("{}: no title", name()))?;
            for key in body
                .lines()
                .filter_map(list)
                .flat_map(str::split_whitespace)
            {
                if let Some(skill) = data.skills.get(key) {
                    let link = format!("/guide/{}#{key}", slug(file));
                    let picture = format!("/skill/{}.png", skill.kind);
                    names.insert(skill.name.clone(), (picture, link));
                }
            }
            titles.insert(slug(file), title.to_string());
            texts.insert(slug(file), body.to_string());
        }
        let mut pages = Vec::new();
        for (part, files) in PARTS {
            for (file, icon) in files {
                let drawing = Drawing {
                    file,
                    titles: &titles,
                    names: &names,
                    lists: &lists,
                };
                pages.push(Page {
                    part,
                    slug: slug(file).to_owned(),
                    title: titles[slug(file)].clone(),
                    picture: lists.icon(icon),
                    blocks: drawing.draw(&texts[slug(file)])?,
                });
            }
        }
        pages.extend(lists.others());
        pages.extend(lists.kinds());

        let parts = PARTS.map(|(part, _)| part).into_iter().chain(LISTED);
        let mut all: Vec<(&str, Vec<&Page>)> = Vec::new();
        for part in parts {
            all.push((part, pages.iter().filter(|p| p.part == part).collect()));
        }
        let link = |p: &Page| context! {slug => p.slug, title => p.title, picture => p.picture};
        let parts = all
            .iter()
            .map(|(name, pages)| {
                let pages: Vec<_> = pages.iter().map(|p| link(p)).collect();
                context! {name, pages}
            })
            .collect();
        let all: Vec<&Page> = all.into_iter().flat_map(|(_, pages)| pages).collect();
        let pages = all
            .iter()
            .enumerate()
            .map(|(i, page)| {
                let previous = i.checked_sub(1).map(|i| link(all[i]));
                let next = all.get(i + 1).map(|p| link(p));
                let Page {
                    part,
                    slug,
                    title,
                    blocks,
                    ..
                } = page;
                let page = context! {part, slug, title, blocks, previous, next};
                (slug.clone(), page)
            })
            .collect();
        Ok(Self { parts, pages })
    }

    pub fn addresses(&self) -> impl Iterator<Item = &str> {
        self.pages.keys().map(String::as_str)
    }

    pub fn page(&self, slug: &str) -> Option<Value> {
        self.pages.get(slug).cloned()
    }
}

/// The list that a line of a page is the place of: `<!-- skills hercules blood_debt -->`.
fn list(line: &str) -> Option<&str> {
    line.trim().strip_prefix("<!-- ")?.strip_suffix(" -->")
}

/// A page's name in its address: its file's, and its folder's for a README.
fn slug(file: &str) -> &str {
    let file = file.strip_suffix("/README").unwrap_or(file);
    file.rsplit('/').next().unwrap_or(file)
}

/// The page that `target` names in `file`: its address, and its title if the guide has it.
fn find<'a>(
    file: &str,
    target: &str,
    titles: &'a HashMap<&str, String>,
) -> Option<(String, Option<&'a str>)> {
    let mut path: Vec<_> = file.split('/').collect();
    path.pop();
    let target = target.strip_suffix(".md")?;
    for part in target.split('/') {
        match part {
            ".." => drop(path.pop()),
            part => path.push(part),
        }
    }
    let path = path.join("/");
    Some(match titles.get(slug(&path)) {
        Some(title) => (format!("/guide/{}", slug(&path)), Some(title)),
        // A page names those at the top of `design/` from any folder.
        None => (format!("{SOURCE}{}.md", slug(target)), None),
    })
}

/// What the text of one page is drawn with.
struct Drawing<'a> {
    file: &'a str,
    titles: &'a HashMap<&'a str, String>,
    names: &'a Names,
    lists: &'a Lists<'a>,
}

impl Drawing<'_> {
    /// The text in blocks: the HTML between two headings or lists, and these.
    fn draw(&self, text: &str) -> Result<Vec<Value>> {
        let mut blocks = Vec::new();
        let mut events = Vec::new();
        let mut linked = false;
        // Of a heading, and how deep in cells and bold words.
        let mut title: Option<String> = None;
        let mut marked = 0;
        for mut event in Parser::new_ext(text, Options::ENABLE_TABLES) {
            match &mut event {
                Event::Start(Tag::Heading { .. }) => {
                    blocks.extend(written(&mut events));
                    title = Some(String::new());
                    continue;
                }
                Event::End(TagEnd::Heading(level)) => {
                    let text = title.take().unwrap_or_default();
                    let id = anchor(&text);
                    let kind = match level {
                        HeadingLevel::H1 | HeadingLevel::H2 => "heading",
                        _ => "subheading",
                    };
                    blocks.push(context! {kind, id, text});
                    continue;
                }
                Event::Text(text) | Event::Code(text) if title.is_some() => {
                    title.get_or_insert_default().push_str(text);
                    continue;
                }
                Event::Html(line) if let Some(name) = list(line) => {
                    blocks.extend(written(&mut events));
                    let list = self.lists.named(name);
                    blocks.push(list.with_context(|| format!("{}: no list {name}", self.file))?);
                    continue;
                }
                Event::InlineHtml(mark) if let Some(mark) = list(mark) => {
                    let icon = mark.strip_prefix("icon ").and_then(|i| self.lists.icon(i));
                    let icon = icon.with_context(|| format!("{}: no {mark}", self.file))?;
                    let icon =
                        format!("<img class=\"icon\" src=\"{icon}\" alt=\"\" loading=\"lazy\">");
                    event = Event::InlineHtml(icon.into());
                }
                // Wide tables scroll by themselves.
                Event::Start(Tag::Table(_)) => {
                    events.push(Event::Html("<div class=\"wide\">".into()))
                }
                Event::End(TagEnd::Table) => {
                    events.extend([event, Event::Html("</div>".into())]);
                    continue;
                }
                Event::Start(Tag::TableCell | Tag::Strong) => marked += 1,
                Event::End(TagEnd::TableCell | TagEnd::Strong) => marked -= 1,
                Event::Start(Tag::Link { dest_url, .. }) => {
                    linked = true;
                    if let Some((url, _)) = find(self.file, dest_url, self.titles) {
                        *dest_url = url.into();
                    }
                }
                Event::End(TagEnd::Link) => linked = false,
                Event::Text(name) if linked => {
                    if let Some((_, Some(title))) = find(self.file, name, self.titles) {
                        *name = title.to_string().into();
                    }
                }
                Event::Text(text) if marked > 0 => {
                    if let Some(pictured) = self.pictured(text) {
                        event = Event::InlineHtml(pictured.into());
                    }
                }
                Event::Code(name) => {
                    if let Some((url, title)) = find(self.file, name, self.titles) {
                        let text = title.map_or(name.clone(), |title| title.to_string().into());
                        let link = Tag::Link {
                            link_type: LinkType::Inline,
                            dest_url: url.into(),
                            title: "".into(),
                            id: "".into(),
                        };
                        events.extend([Event::Start(link), Event::Text(text)]);
                        event = Event::End(TagEnd::Link);
                    }
                }
                _ => {}
            }
            events.push(event);
        }
        blocks.extend(written(&mut events));
        Ok(blocks)
    }

    /// Names of items and skills with their pictures, if `text` is nothing else.
    fn pictured(&self, text: &str) -> Option<String> {
        let between = [" / ", ", "].into_iter().find(|b| text.contains(b));
        let names: Vec<_> = match between {
            Some(between) => text.split(between).collect(),
            None => vec![text],
        };
        let mut out = Vec::new();
        for name in names {
            // The game writes its names in one word.
            let word = name.replace(' ', "");
            let place = self.names.get(&word);
            let (picture, link) = place.or_else(|| self.names.get(&word.to_lowercase()))?;
            out.push(format!(
                "<a class=\"named\" href=\"{link}\"><img src=\"{picture}\" alt=\"\" \
                 loading=\"lazy\">{name}</a>"
            ));
        }
        Some(out.join(" "))
    }
}

/// What a heading is called in an address.
fn anchor(text: &str) -> String {
    let words = text.split(|c: char| !c.is_alphanumeric());
    let words: Vec<_> = words
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    words.join("-")
}

/// The text so far, if there is any.
fn written(events: &mut Vec<Event>) -> Option<Value> {
    let mut out = String::new();
    html::push_html(&mut out, events.drain(..));
    // The website allows no styles in its pages.
    let out = out.replace(" style=\"text-align: right\"", " class=\"number\"");
    (!out.trim().is_empty())
        .then(|| context! {kind => "text", html => Value::from_safe_string(out)})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lists;
    use data::NodeKind;

    /// A page shows each skill a hero can learn, and each kind of item has its place.
    #[test]
    fn the_guide_has_every_skill_and_kind() {
        let data = data::of(Lang::En);
        for lang in ["", "tr/"] {
            let design = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../design");
            let mut shown = Vec::new();
            for (file, _) in PARTS.iter().flat_map(|(_, files)| files.iter()) {
                let text =
                    std::fs::read_to_string(design.join(format!("{lang}{file}.md"))).unwrap();
                let lists: Vec<_> = text.lines().filter_map(list).collect();
                shown.extend(lists.join(" ").split(' ').map(str::to_owned));
            }
            for (key, skill) in &data.skills {
                let learned = data
                    .tree
                    .nodes
                    .iter()
                    .any(|n| n.kind == NodeKind::Skill(skill.kind));
                assert!(!learned || shown.contains(key), "{lang} has no {key}");
            }
        }
        let kinds = || {
            lists::KINDS
                .iter()
                .flat_map(|(_, pages)| pages.iter().copied().flatten())
        };
        for item in data.all_items() {
            assert!(
                kinds().any(|k| *k == lists::shelf(item)),
                "no {}",
                item.kind_key
            );
        }
    }
}
