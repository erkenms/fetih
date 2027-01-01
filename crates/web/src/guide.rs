use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result};
use data::Lang;
use minijinja::{Value, context};
use pulldown_cmark::{Event, HeadingLevel, LinkType, Options, Parser, Tag, TagEnd, html};

const SOURCE: &str = "https://github.com/erkenms/fetih/blob/main/design/";

/// The pages of `design/` in the order of the guide, under the website's word for each part.
const PARTS: [(&str, &[&str]); 5] = [
    ("guide_game", &["game", "systems/hero", "systems/growth"]),
    (
        "guide_classes",
        &[
            "classes/README",
            "classes/trojan",
            "classes/warrior",
            "classes/archer",
            "classes/ninja",
            "classes/monk",
            "classes/pirate",
            "classes/taoist",
        ],
    ),
    (
        "guide_fighting",
        &[
            "systems/fighting",
            "systems/monsters",
            "systems/pk",
            "systems/arena",
            "systems/limits",
            "systems/controller",
        ],
    ),
    (
        "guide_goods",
        &[
            "systems/gear",
            "systems/loot",
            "systems/shops",
            "systems/trade",
        ],
    ),
    (
        "guide_world",
        &[
            "systems/camps",
            "systems/tower",
            "systems/steeds",
            "systems/friends",
            "systems/sides",
            "systems/sounds",
        ],
    ),
];

/// The guide in one language.
#[derive(Default)]
pub struct Guide {
    pub parts: Value,
    pages: HashMap<&'static str, Value>,
}

impl Guide {
    /// Reads `design`, whose Turkish is in its folder `tr`.
    pub fn read(design: &Path, lang: Lang) -> Result<Self> {
        let root = match lang {
            Lang::En => design.to_path_buf(),
            Lang::Tr => design.join("tr"),
        };
        let files = || PARTS.iter().flat_map(|(_, files)| files.iter().copied());
        let mut texts = HashMap::new();
        let mut titles = HashMap::new();
        for file in files() {
            let path = root.join(format!("{file}.md"));
            let name = || path.display().to_string();
            let text = std::fs::read_to_string(&path).with_context(name)?;
            let (title, body) = text
                .strip_prefix("# ")
                .and_then(|text| text.split_once('\n'))
                .with_context(|| format!("{}: no title", name()))?;
            titles.insert(slug(file), title.to_string());
            texts.insert(slug(file), body.to_string());
        }
        let link = |file| context! {slug => slug(file), title => titles[slug(file)]};
        let parts = PARTS
            .iter()
            .map(|(name, files)| {
                let pages: Vec<_> = files.iter().copied().map(link).collect();
                context! {name, pages}
            })
            .collect();
        let all: Vec<_> = files().collect();
        let pages = all
            .iter()
            .enumerate()
            .map(|(i, file)| {
                let text = Value::from_safe_string(draw(file, &texts[slug(file)], &titles));
                let previous = i.checked_sub(1).map(|i| link(all[i]));
                let next = all.get(i + 1).copied().map(link);
                let title = &titles[slug(file)];
                (slug(file), context! {title, text, previous, next})
            })
            .collect();
        Ok(Self { parts, pages })
    }

    pub fn page(&self, slug: &str) -> Option<Value> {
        self.pages.get(slug).cloned()
    }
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

fn draw(file: &str, text: &str, titles: &HashMap<&str, String>) -> String {
    let lower = |level| match level {
        HeadingLevel::H1 | HeadingLevel::H2 => HeadingLevel::H3,
        _ => HeadingLevel::H4,
    };
    let mut events = Vec::new();
    let mut linked = false;
    for mut event in Parser::new_ext(text, Options::ENABLE_TABLES) {
        match &mut event {
            Event::Start(Tag::Heading { level, .. }) | Event::End(TagEnd::Heading(level)) => {
                *level = lower(*level);
            }
            // Wide tables scroll by themselves.
            Event::Start(Tag::Table(_)) => events.push(Event::Html("<div class=\"wide\">".into())),
            Event::End(TagEnd::Table) => {
                events.extend([event, Event::Html("</div>".into())]);
                continue;
            }
            Event::Start(Tag::Link { dest_url, .. }) => {
                linked = true;
                if let Some((url, _)) = find(file, dest_url, titles) {
                    *dest_url = url.into();
                }
            }
            Event::End(TagEnd::Link) => linked = false,
            Event::Text(name) if linked => {
                if let Some((_, Some(title))) = find(file, name, titles) {
                    *name = title.to_string().into();
                }
            }
            Event::Code(name) => {
                if let Some((url, title)) = find(file, name, titles) {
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
    let mut out = String::new();
    html::push_html(&mut out, events.into_iter());
    // The website allows no styles in its pages.
    out.replace(" style=\"text-align: right\"", " class=\"number\"")
}
