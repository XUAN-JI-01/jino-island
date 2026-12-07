//! Read a DAV multistatus response once and retain the fields this application understands.
use roxmltree::{Document, Node};
use url::Url;

#[derive(Default)]
pub(super) struct Reply {
    pub(super) resources: Vec<Resource>,
    principals: Vec<String>,
    homes: Vec<String>,
    pub(super) data: Vec<String>,
    pub(super) error: Option<u16>,
}
pub(super) struct Resource {
    pub(super) href: String,
    pub(super) calendar: bool,
    events: bool,
}
fn named(node: Node<'_, '_>, name: &str) -> bool {
    node.is_element() && node.tag_name().name().eq_ignore_ascii_case(name)
}
fn text(node: Node<'_, '_>) -> String {
    node.children()
        .filter(|n| n.is_text())
        .filter_map(|n| n.text())
        .collect()
}
fn extract(doc: Document<'_>) -> Reply {
    let mut reply = Reply::default();
    for n in doc.descendants().filter(Node::is_element) {
        let name = n.tag_name().name();
        match name {
            "response" => {
                let Some(href) = n
                    .children()
                    .find(|v| named(*v, "href"))
                    .and_then(|v| v.text())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    continue;
                };
                let calendar = n
                    .descendants()
                    .filter(|v| named(*v, "resourcetype"))
                    .any(|t| t.children().any(|c| named(c, "calendar")));
                let component = n
                    .descendants()
                    .find(|v| named(*v, "supported-calendar-component-set"));
                let events = component.is_none_or(|set| {
                    set.children().any(|c| {
                        named(c, "comp")
                            && c.attribute("name")
                                .is_some_and(|v| v.eq_ignore_ascii_case("VEVENT"))
                    })
                });
                reply.resources.push(Resource {
                    href: href.to_owned(),
                    calendar,
                    events,
                });
            }
            "current-user-principal" | "calendar-home-set" => {
                let list = if name == "calendar-home-set" {
                    &mut reply.homes
                } else {
                    &mut reply.principals
                };
                for href in n
                    .descendants()
                    .filter(|v| named(*v, "href"))
                    .filter_map(|v| v.text())
                {
                    let value = href.trim();
                    if !value.is_empty() && !list.iter().any(|s| s == value) {
                        list.push(value.to_owned());
                    }
                }
            }
            "calendar-data" => reply.data.push(text(n)),
            "status" if reply.error.is_none() => {
                let mut fields = n.text().unwrap_or_default().split_ascii_whitespace();
                if fields
                    .next()
                    .is_some_and(|protocol| protocol.starts_with("HTTP/"))
                {
                    reply.error = fields
                        .next()
                        .and_then(|s| s.parse::<u16>().ok())
                        .filter(|code| *code >= 400);
                }
            }
            _ => {}
        }
    }
    reply
}
impl Reply {
    pub(super) fn multistatus(markup: &str) -> Option<Self> {
        let xml = Document::parse(markup).ok()?;
        xml.root_element()
            .has_tag_name(("DAV:", "multistatus"))
            .then(|| extract(xml))
    }
    pub(super) fn read(markup: &str) -> Self {
        if let Ok(doc) = Document::parse(markup) {
            return extract(doc);
        }
        // Local imports and protocol tests can supply individual DAV elements without the root's namespace bindings.
        let fragment = markup.trim_start_matches('\u{feff}').trim_start();
        let fragment = if fragment.starts_with("<?xml") {
            fragment.split_once("?>").map_or(fragment, |(_, s)| s)
        } else {
            fragment
        };
        let wrapped = format!(
            r#"<root xmlns:d="DAV:" xmlns:D="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:C="urn:ietf:params:xml:ns:caldav">{fragment}</root>"#
        );
        Document::parse(&wrapped).map(extract).unwrap_or_default()
    }
    pub(super) fn related(&self, property: &str, base: &str) -> Vec<String> {
        let Ok(root) = Url::parse(base) else {
            return vec![];
        };
        let paths = match property {
            "calendar-home-set" => &self.homes,
            "current-user-principal" => &self.principals,
            _ => return vec![],
        };
        paths
            .iter()
            .filter_map(|p| root.join(p).ok().map(String::from))
            .collect()
    }
    pub(super) fn collections(&self, base: &str, legacy: bool) -> Vec<String> {
        let Ok(root) = Url::parse(base) else {
            return vec![];
        };
        let mut paths = Vec::new();
        let mut guessed = None;
        let mut typed = false;
        for resource in &self.resources {
            let Ok(target) = root.join(&resource.href) else {
                continue;
            };
            if resource.calendar {
                typed = true;
                let path = target.as_str();
                if resource.events && !paths.iter().any(|v| v == path) {
                    paths.push(path.to_string());
                }
            } else if legacy && guessed.is_none() {
                let path = target.path().trim_end_matches('/');
                if path != root.path().trim_end_matches('/')
                    && !path.contains("principals")
                    && !path.contains("calendar-home")
                    && path.rsplit('/').next().is_some_and(super::looks_like_uuid)
                {
                    guessed = Some(target.to_string());
                }
            }
        }
        if !typed {
            paths.extend(guessed);
        }
        paths
    }
}
#[cfg(test)]
pub(super) fn responses(xml: &str) -> Vec<(String, bool, bool)> {
    Reply::read(xml)
        .resources
        .into_iter()
        .map(|resource| {
            let trailing = resource.href.ends_with('/');
            (resource.href, resource.calendar, trailing)
        })
        .collect()
}
#[cfg(test)]
pub(super) fn property_hrefs(xml: &str, property: &str, base: &str) -> Vec<String> {
    Reply::read(xml).related(property, base)
}
#[cfg(test)]
pub(super) fn calendar_collections(xml: &str, base: &str) -> Vec<String> {
    Reply::read(xml).collections(base, true)
}
#[cfg(test)]
pub(super) fn calendar_data(xml: &str) -> Vec<String> {
    Reply::read(xml).data
}
#[cfg(test)]
pub(super) fn event_calendars(xml: &str, base: &str) -> Vec<String> {
    Reply::read(xml).collections(base, false)
}
#[cfg(test)]
pub(super) fn pick_calendar(xml: &str, base: &str) -> Option<String> {
    calendar_collections(xml, base).into_iter().next()
}
#[cfg(test)]
pub(super) fn calendar_home(xml: &str, base: &str) -> Option<String> {
    property_hrefs(xml, "calendar-home-set", base)
        .into_iter()
        .next()
}
#[cfg(test)]
pub(super) fn unescape_xml(xml: &str) -> String {
    crate::mail_format::decode(xml)
        .trim_matches('\u{feff}')
        .to_owned()
}
