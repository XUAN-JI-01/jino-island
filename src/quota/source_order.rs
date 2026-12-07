use super::{Config, Provider};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum QuotaSource {
    Account(usize),
    Jimeng,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SourceList {
    All,
    Enabled,
    Pinned,
}

impl Config {
    pub(crate) fn sources(&self, list: SourceList, include_jimeng: bool) -> Vec<QuotaSource> {
        let mut sources = Vec::with_capacity(self.accounts.len() + usize::from(include_jimeng));
        for (index, account) in self.accounts.iter().enumerate() {
            if list == SourceList::All
                || account.enabled && (list != SourceList::Pinned || account.pinned)
            {
                sources.push(QuotaSource::Account(index));
            }
        }
        let position = match self.jimeng_position {
            Some(position) => sources
                .partition_point(|s| matches!(*s, QuotaSource::Account(index) if index < position)),
            None if list == SourceList::All => 0,
            None => {
                sources.sort_by_key(|s| match *s {
                    QuotaSource::Account(index) => match self.accounts[index].provider {
                        Provider::WorkBuddy => 1,
                        Provider::DeepSeek => 2,
                        _ => 0,
                    },
                    QuotaSource::Jimeng => 3,
                });
                sources.len()
            }
        };
        if include_jimeng {
            sources.insert(position, QuotaSource::Jimeng);
        }
        sources
    }

    pub fn pinned_indices(&self) -> Vec<usize> {
        self.sources(SourceList::Pinned, false)
            .into_iter()
            .filter_map(|s| match s {
                QuotaSource::Account(i) => Some(i),
                QuotaSource::Jimeng => None,
            })
            .collect()
    }

    /// Move one visible settings row to the other's position. The account vector
    /// remains the sole owner of accounts; the built-in balance needs only a slot.
    pub(crate) fn reorder_sources(&mut self, from: usize, to: usize) -> bool {
        let mut sources = self.sources(SourceList::All, true);
        if from == to || from >= sources.len() || to >= sources.len() {
            return false;
        }
        let moved = sources.remove(from);
        sources.insert(to, moved);
        self.jimeng_position = sources
            .iter()
            .position(|&source| source == QuotaSource::Jimeng);
        if let QuotaSource::Account(old) = moved {
            let destination = sources[..to]
                .iter()
                .filter(|source| matches!(source, QuotaSource::Account(_)))
                .count();
            let account = self.accounts.remove(old);
            self.accounts.insert(destination, account);
        }
        true
    }

    pub(crate) fn remove_source(&mut self, id: &str) {
        if let Some(index) = self.accounts.iter().position(|account| account.id == id) {
            self.accounts.remove(index);
            if let Some(position) = self.jimeng_position.as_mut() {
                if index < *position {
                    *position -= 1;
                }
            }
        }
    }

    pub fn move_account(&mut self, from: &str, to: &str) {
        let sources = self.sources(SourceList::All, true);
        let position = |id: &str| {
            sources.iter().position(|source| match *source {
                QuotaSource::Account(index) => self.accounts[index].id == id,
                QuotaSource::Jimeng => false,
            })
        };
        if let (Some(from), Some(to)) = (position(from), position(to)) {
            self.reorder_sources(from, to);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn legacy() -> Config {
        Config::from_json(&json!({
            "selected":"b", "accounts":[
                {"id":"a","provider":"WorkBuddy","source":"","alias":"A","enabled":true,"pinned":true},
                {"id":"b","provider":"Codex","source":"","alias":"B","enabled":true,"pinned":true},
                {"id":"c","provider":"Codex","source":"","alias":"C","enabled":false,"pinned":true}
            ]
        }))
    }

    fn names(config: &Config, set: SourceList) -> Vec<&str> {
        config
            .sources(set, true)
            .into_iter()
            .map(|source| match source {
                QuotaSource::Account(i) => config.accounts[i].id.as_str(),
                QuotaSource::Jimeng => "jimeng",
            })
            .collect()
    }

    #[test]
    fn old_profiles_keep_their_display_until_a_user_reorders() {
        let c = legacy();
        assert_eq!(names(&c, SourceList::All), ["jimeng", "a", "b", "c"]);
        assert_eq!(names(&c, SourceList::Pinned), ["b", "a", "jimeng"]);
        assert!(c.json().get("jimeng_position").is_none());
    }

    #[test]
    fn move_every_source_through_every_slot_then_reload() {
        for from in 0..4 {
            for to in 0..4 {
                let mut c = legacy();
                let mut expected = vec!["jimeng", "a", "b", "c"];
                let moved = expected.remove(from);
                expected.insert(to, moved);
                assert_eq!(c.reorder_sources(from, to), from != to);
                let c = Config::from_json(&c.json());
                assert_eq!(names(&c, SourceList::All), expected);
                if from != to {
                    expected.retain(|id| *id != "c");
                    assert_eq!(names(&c, SourceList::Pinned), expected);
                    assert_eq!(names(&c, SourceList::Enabled), expected);
                    assert_eq!(c.selected, "b");
                }
            }
        }
    }

    #[test]
    fn removed_and_new_accounts_keep_the_position_of_survivors() {
        let mut c = legacy();
        c.reorder_sources(0, 2);
        c.remove_source("a");
        let mut newly_added = c.accounts[1].clone();
        newly_added.id = "d".into();
        c.accounts.push(newly_added);
        assert_eq!(names(&c, SourceList::All), ["b", "jimeng", "c", "d"]);
        assert!(!c.reorder_sources(50, 0));
        assert!(!c.reorder_sources(0, 50));
        let mut corrupt = c.json();
        corrupt["jimeng_position"] = json!(999);
        assert_eq!(
            names(&Config::from_json(&corrupt), SourceList::All),
            ["b", "c", "d", "jimeng"]
        );
    }
}
