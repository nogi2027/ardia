use super::*;
use ardia_state::{
    Action,
    profile_circles::{data_of, representative, sharing_profiles},
    settings::SettingsPatch,
};
use serde_json::json;

pub const PREFIX: &str = "pcfg:";
pub struct ProfileConfig(pub CycleContext);

pub(super) fn active(link: &ardia_state::sync::ProfileLink) -> bool {
    link.enabled && link.extra.get("retire") != Some(&Value::Bool(true))
}

impl Adapter for ProfileConfig {
    fn prefix(&self) -> &str {
        PREFIX
    }
    fn adopt_remote_on_join(&self) -> bool {
        true
    }
    fn publish_after_pull(&self) -> bool {
        true
    }

    fn extract(&mut self, cx: &ExtractContext) -> Option<Extraction> {
        let state = self.0.view.state();
        let links = self.0.doc.lock().profiles.clone();
        let mut values = IndexMap::new();
        for (id, link) in &links {
            if !active(link) {
                continue;
            }
            let key = format!("{PREFIX}{}", link.sync_id);
            if cx.state().unapplied.contains(&key)
                || cx.remote(&key).is_some_and(|v| {
                    !v.is_null() && (v["version"] != 1 || cx.base_json(&key).is_none())
                })
            {
                continue;
            }
            let space = ProfileId::new(id.as_str());
            let Some(owner) = data_of(&state, &space) else {
                continue;
            };
            if owner != *id
                && ardia_state::profile_circles::owns_shared_data(&state, &space)
                && self.0.data_profile(&space).is_none()
            {
                continue;
            }
            let Some(target) = links.get(&owner).filter(|l| active(l)) else {
                continue;
            };
            let mut row = json!({"version":1,"owner":target.sync_id});
            if let Some(name) = state.settings.local_profile_names.get(id) {
                row["name"] = json!(name);
            }
            values.insert(key, row);
        }
        Some(app::profile_extraction(values, &self.0, cx))
    }

    fn apply(
        &mut self,
        visible: &IndexMap<String, Value>,
        changed: &IndexSet<String>,
        records: &ApplyRecords,
    ) -> bool {
        let links = self.0.doc.lock().profiles.clone();
        let local = |sync: &str| {
            links
                .iter()
                .find(|(_, l)| active(l) && l.sync_id == sync)
                .map(|(id, _)| ProfileId::new(id.as_str()))
        };
        let host = &self.0.host;
        if records.held() || !host.state().settings.spaces_enabled {
            return false;
        }
        let mut names = Vec::new();
        let mut moves = Vec::new();
        for key in changed {
            let Some(row) = visible.get(key).filter(|v| v["version"] == 1) else {
                continue;
            };
            let Some(owner) = row["owner"].as_str() else {
                continue;
            };
            let (Some(id), Some(target)) = (local(record_id(PREFIX, key)), local(owner)) else {
                records.defer(key);
                continue;
            };
            if let Some(name) = row["name"].as_str().filter(|n| {
                !n.trim().is_empty() && n.len() <= 1024 && !n.contains(char::is_control)
            }) {
                names.push((id.to_string(), name.to_owned()));
            }
            moves.push((id, target, key));
        }
        moves.sort_by_key(|(id, target, _)| id != target);
        for (id, target, key) in moves {
            let state = host.state();
            let current = data_of(&state, &id);
            if current.as_deref() == Some(target.as_str()) {
                continue;
            }
            if let Some(source) = current.as_ref().and_then(|old| links.get(old))
                && sharing_profiles(&state, &id).is_empty()
                && visible
                    .values()
                    .any(|row| row["version"] == 1 && row["owner"] == source.sync_id)
            {
                records.defer(key);
                continue;
            }
            let Some(with) = representative(&state, target.as_str()) else {
                records.defer(key);
                continue;
            };
            if !state.settings.spaces_enabled
                || !state.profiles.contains_key(&id)
                || records.held()
                || host
                    .dispatch_started_by_sync(Action::ShareProfileData {
                        profile: id.clone(),
                        with,
                    })
                    .is_err()
                || data_of(&host.state(), &id).as_deref() != Some(target.as_str())
            {
                records.defer(key);
            }
        }
        let state = host.state();
        let mut updated = state.settings.local_profile_names.clone();
        for (owner, name) in names {
            if representative(&state, &owner).is_some() {
                updated.insert(owner, name);
            }
        }
        updated == state.settings.local_profile_names
            || host
                .dispatch_started_by_sync(Action::UpdateSettings {
                    patch: SettingsPatch::new().set("localProfileNames", updated),
                    from_sync: false,
                })
                .is_ok()
    }
}
