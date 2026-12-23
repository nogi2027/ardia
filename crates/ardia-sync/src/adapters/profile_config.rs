use super::*;
use ardia_state::{
    Action,
    profile_circles::{data_of, representative, sharing_profiles},
    settings::SettingsPatch,
};
use serde_json::json;

pub const PREFIX: &str = "pcfg:";
pub const SCOPE: &str = "profiles";

pub(crate) fn adapters(cx: &CycleContext) -> Vec<Box<dyn Adapter>> {
    refreshing(
        cx,
        None,
        vec![from_session(Box::new(ProfileConfig(cx.clone())))],
    )
}

impl crate::SyncEngine {
    pub(crate) fn sync_profile_config(
        &self,
        inner: &mut crate::Inner,
        vault: &crate::Vault,
        cx: &mut CycleContext,
        retiring: bool,
    ) -> Result<u64, crate::TransportError> {
        if retiring || !cx.view.state().settings.spaces_enabled {
            return Ok(0);
        }
        let pending = self.sync_one(
            inner,
            SCOPE,
            vault,
            &cx.device_id,
            &mut adapters(cx),
            Some(&cx.view),
        )?;
        let scope = &inner.scopes[SCOPE];
        cx.configured = Arc::new(
            scope
                .records
                .iter()
                .filter_map(|(key, row)| {
                    let id = key.strip_prefix(PREFIX)?;
                    (row.v["version"] == 1
                        && !scope.unapplied.contains(key)
                        && row.v["owner"].is_string())
                    .then(|| id.to_owned())
                })
                .collect(),
        );
        Ok(pending)
    }
}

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
        if !state.settings.spaces_enabled || !self.0.host.state().settings.spaces_enabled {
            return None;
        }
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
            let profile = &state.profiles[&space];
            let mode = if profile.global_top_apps() {
                "all"
            } else if profile.share_top_apps {
                "profile"
            } else {
                "none"
            };
            values.insert(
                key,
                json!({
                    "version":1, "owner":target.sync_id,
                    "name":state.settings.local_profile_names.get(id),
                    "icon":state.settings.local_profile_icons.get(id),
                    "topApps":mode
                }),
            );
        }
        let removed = self.0.removed_profile_keys.clone();
        Some(Extraction::of(values).ignoring(move |key| {
            !removed.contains(&format!("{PROFILE}{}", record_id(PREFIX, key)))
        }))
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
        let mut metadata = Vec::new();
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
            metadata.push((id.clone(), row, key));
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
        if !state.settings.spaces_enabled || records.held() {
            return false;
        }
        let mut names = state.settings.local_profile_names.clone();
        let mut icons = state.settings.local_profile_icons.clone();
        for (id, row, key) in metadata {
            if representative(&state, id.as_str()).is_some() {
                for (field, map) in [("name", &mut names), ("icon", &mut icons)] {
                    match row.get(field) {
                        Some(Value::String(text))
                            if !text.trim().is_empty()
                                && text.len() <= 1024
                                && !text.contains(char::is_control) =>
                        {
                            map.insert(id.to_string(), text.clone());
                        }
                        Some(Value::Null) => {
                            map.shift_remove(id.as_str());
                        }
                        _ => {}
                    }
                }
            }
            if let Some(mode @ ("none" | "profile" | "all")) = row["topApps"].as_str()
                && let Some(p) = state.profiles.get(&id)
                && (p.share_top_apps != (mode == "profile")
                    || p.global_top_apps() != (mode == "all"))
                && host
                    .dispatch_started_by_sync(Action::UpdateProfile {
                        profile: id,
                        patch: ardia_state::ProfilePatch {
                            share_top_apps: Some(mode == "profile"),
                            global_top_apps: Some(mode == "all"),
                            ..Default::default()
                        },
                    })
                    .is_err()
            {
                records.defer(key);
            }
        }
        (names == state.settings.local_profile_names && icons == state.settings.local_profile_icons)
            || host
                .dispatch_started_by_sync(Action::UpdateSettings {
                    patch: SettingsPatch::new()
                        .set("localProfileNames", names)
                        .set("localProfileIcons", icons),
                    from_sync: false,
                })
                .is_ok()
    }
}
