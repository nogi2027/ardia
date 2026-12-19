use super::*;
use ardia_state::{
    Action,
    profile_circles::{data_of, representative},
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
            let Some(owner) = data_of(&state, &ProfileId::new(id.as_str())) else {
                continue;
            };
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
            if data_of(&state, &id).as_deref() == Some(target.as_str()) {
                continue;
            }
            let owns_folder = state.profiles.get(&id).is_some_and(|p| p.data_id.is_none());
            if owns_folder
                && !ardia_state::profile_circles::owns_shared_data(&state, &id)
                && visible
                    .values()
                    .any(|row| row["version"] == 1 && row["owner"] == links[id.as_str()].sync_id)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::{
        data_engine::fake,
        tests_support::{MemoryTransport, run_cycle},
    };
    use ardia_state::profile_circles::Destination;
    use ardia_state::{sync::ProfileLink, sync_engine::scope::ScopeState};

    fn device(device: &str) -> (CycleContext, [ProfileId; 3]) {
        let (cx, _) = fake::context(BrowserState::default(), device);
        let ids = ["home", "side", "work"].map(|sync| {
            let id = ProfileId::new(format!("{device}-{sync}"));
            cx.host
                .dispatch(Action::CreateProfileAs {
                    id: id.clone(),
                    name: sync.to_owned(),
                    color: None,
                    icon: None,
                })
                .unwrap();
            cx.doc.lock().profiles.insert(
                id.to_string(),
                ProfileLink {
                    sync_id: sync.into(),
                    enabled: true,
                    extra: Default::default(),
                },
            );
            id
        });
        cx.host
            .dispatch(Action::ShareProfileData {
                profile: ids[1].clone(),
                with: ids[0].clone(),
            })
            .unwrap();
        cx.host
            .dispatch(Action::UpdateSettings {
                patch: SettingsPatch::new().set("spacesEnabled", true),
                from_sync: false,
            })
            .unwrap();
        (cx, ids)
    }

    fn cycle(t: &MemoryTransport, cx: &CycleContext, scope: &mut ScopeState) {
        run_cycle(t, "app", scope, &cx.device_id, app_adapters(cx, false));
    }

    #[test]
    fn moves_and_names_follow_sync_ids_across_machines() {
        let transport = MemoryTransport::default();
        let (a, [home, side, work]) = device("AAAA");
        let (b, [h, s, w]) = device("BBBB");
        let mut left = ScopeState::default();
        let mut right = ScopeState::default();
        let mut names = a.host.state().settings.local_profile_names.clone();
        names.insert(home.to_string(), "Personal".into());
        a.host
            .dispatch(Action::UpdateSettings {
                patch: SettingsPatch::new().set("localProfileNames", names),
                from_sync: false,
            })
            .unwrap();
        cycle(&transport, &a, &mut left);
        cycle(&transport, &a, &mut left);
        cycle(&transport, &b, &mut right);
        assert_eq!(
            b.host.state().settings.local_profile_names[h.as_str()],
            "Personal"
        );
        assert_eq!(right.records["share:side"].v, json!({"o":"home"}));
        a.host
            .dispatch(Action::MoveSpace(
                home.clone(),
                Destination::Existing(work.clone()),
            ))
            .unwrap();
        cycle(&transport, &a, &mut left);
        cycle(&transport, &b, &mut right);
        assert_eq!(b.data_profile(&h), Some(s.clone()));
        assert_eq!(b.data_profile(&w), Some(w.clone()));
        assert_eq!(data_of(&b.host.state(), &h), Some(w.to_string()));
        assert_eq!(data_of(&b.host.state(), &s), Some(h.to_string()));
        assert!(!right.records.contains_key("share:home"));
        b.host
            .dispatch(Action::MoveSpace(
                h.clone(),
                Destination::Existing(s.clone()),
            ))
            .unwrap();
        b.host
            .dispatch(Action::MoveSpace(s, Destination::Existing(w)))
            .unwrap();
        cycle(&transport, &b, &mut right);
        cycle(&transport, &a, &mut left);
        assert_eq!(left.records["share:side"].v, json!({"o":"work"}));
        assert_eq!(a.data_profile(&home), Some(home.clone()));
        assert_eq!(data_of(&a.host.state(), &side), Some(work.to_string()));
        assert_eq!(
            a.host.state().settings.local_profile_names[home.as_str()],
            "Personal"
        );
    }

    #[test]
    fn older_clients_and_unknown_config_versions_keep_legacy_links() {
        let transport = MemoryTransport::default();
        let (cx, [home, side, _]) = device("AAAA");
        let mut scope = ScopeState::default();
        cx.host
            .dispatch(Action::UpdateSettings {
                patch: SettingsPatch::new().set("spacesEnabled", false),
                from_sync: false,
            })
            .unwrap();
        cycle(&transport, &cx, &mut scope);
        cycle(&transport, &cx, &mut scope);
        assert!(!scope.records.keys().any(|k| k.starts_with(PREFIX)));
        assert_eq!(scope.records["share:side"].v, json!({"o":"home"}));
        let future = json!({"version":2,"owner":"work"});
        transport.inject("app", "ZZZZ", vec![("pcfg:side", future.clone())]);
        cx.host
            .dispatch(Action::UpdateSettings {
                patch: SettingsPatch::new().set("spacesEnabled", true),
                from_sync: false,
            })
            .unwrap();
        cycle(&transport, &cx, &mut scope);
        cycle(&transport, &cx, &mut scope);
        assert_eq!(scope.records["pcfg:side"].v, future);
        assert_eq!(data_of(&cx.host.state(), &side), Some(home.to_string()));
    }
}
