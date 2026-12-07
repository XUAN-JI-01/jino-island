//! Persist source identifiers and opt-ins. Notification bodies never enter this format.
use super::{config_dir, file_commit};
use serde::{
    de::{SeqAccess, Visitor},
    ser::SerializeSeq,
    Deserialize, Deserializer, Serialize, Serializer,
};
use serde_json::Value;
use std::{
    fmt, fs,
    io::{self, BufReader, BufWriter, Write},
    path::Path,
};

type App = (String, String, bool);
const NAME: &str = "notification-apps.json";

#[derive(Default, Debug, Clone)]
pub struct NotificationApps {
    pub items: Vec<App>,
}

#[derive(Serialize)]
struct Entry<'a> {
    id: &'a str,
    name: &'a str,
    enabled: bool,
}
struct AppList;
impl<'de> Visitor<'de> for AppList {
    type Value = NotificationApps;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a notification source list")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut data: A) -> Result<Self::Value, A::Error> {
        let mut result = NotificationApps::default();
        while let Some(row) = data.next_element::<Value>()? {
            if let Value::Object(mut fields) = row {
                if let (
                    Some(Value::String(id)),
                    Some(Value::String(name)),
                    Some(Value::Bool(enabled)),
                ) = (
                    fields.remove("id"),
                    fields.remove("name"),
                    fields.remove("enabled"),
                ) {
                    result.items.push((id, name, enabled));
                }
            }
        }
        Ok(result)
    }
}
impl<'de> Deserialize<'de> for NotificationApps {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_seq(AppList)
    }
}
impl Serialize for NotificationApps {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut seq = s.serialize_seq(Some(self.items.len()))?;
        for (id, name, enabled) in &self.items {
            seq.serialize_element(&Entry {
                id,
                name,
                enabled: *enabled,
            })?;
        }
        seq.end()
    }
}
impl NotificationApps {
    pub fn load() -> Self {
        let input = fs::File::open(config_dir().join(NAME));
        input
            .ok()
            .and_then(|f| serde_json::from_reader(BufReader::new(f)).ok())
            .unwrap_or_default()
    }
    fn store(&self, root: &Path) -> io::Result<()> {
        fs::create_dir_all(root)?;
        file_commit::write_with(&root.join(NAME), |file| {
            let mut writer = BufWriter::new(file);
            serde_json::to_writer(&mut writer, self).map_err(io::Error::other)?;
            writer.flush()
        })
    }
    pub fn save(&self) {
        let _ = self.store(&config_dir());
    }
    pub fn observe(&mut self, id: &str, name: &str) -> bool {
        if let Some((_, _, saved)) = self.items.iter().find(|(known, _, _)| known == id) {
            return *saved;
        }
        self.items.push((id.into(), name.into(), true));
        self.save();
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_json_preserves_disables_skips_malformed_rows_and_drops_message_fields() {
        let raw=br#"[{"id":"wx","name":"WeChat","enabled":false,"body":"secret"},42,{"id":"broken","enabled":true},{"id":"qq","name":"QQ","enabled":true}]"#;
        let apps = serde_json::from_slice::<NotificationApps>(raw).unwrap();
        assert_eq!(
            apps.items,
            vec![
                ("wx".into(), "WeChat".into(), false),
                ("qq".into(), "QQ".into(), true)
            ]
        );
        let saved = serde_json::to_vec(&apps).unwrap();
        assert!(!String::from_utf8_lossy(&saved).contains("secret"));
        assert_eq!(
            serde_json::from_slice::<NotificationApps>(&saved)
                .unwrap()
                .items,
            apps.items
        );
    }
}
