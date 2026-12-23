use crate::{BrowserState, ProfileId};

#[derive(Clone, Debug, PartialEq)]
pub enum Destination {
    Existing(ProfileId),
    New(String),
}

pub fn data_of(state: &BrowserState, id: &ProfileId) -> Option<String> {
    let profile = state.profiles.get(id)?;
    Some(
        profile
            .data_id
            .clone()
            .unwrap_or_else(|| profile.id.to_string()),
    )
}

pub fn representative(state: &BrowserState, owner: &str) -> Option<ProfileId> {
    let original = ProfileId::new(owner);
    std::iter::once(&original)
        .chain(state.profile_order.iter())
        .find(|id| data_of(state, id).as_deref() == Some(owner))
        .cloned()
}

pub fn owns_shared_data(state: &BrowserState, id: &ProfileId) -> bool {
    state
        .profiles
        .values()
        .any(|p| p.id != *id && p.data_id.as_deref() == Some(id.as_str()))
}

pub fn can_delete_profile(state: &BrowserState, id: &ProfileId) -> bool {
    let Some(owner) = data_of(state, id) else {
        return false;
    };
    let members = shared_with(state, id);
    members.len() < state.profiles.len()
        && !members
            .iter()
            .any(|member| member.as_str() != owner && owns_shared_data(state, member))
}

pub fn can_delete_space(state: &BrowserState, id: &ProfileId) -> bool {
    !owns_shared_data(state, id) && !sharing_profiles(state, id).is_empty()
}

pub fn local_name(state: &BrowserState, owner: &str) -> String {
    state
        .settings
        .local_profile_names
        .get(owner)
        .cloned()
        .unwrap_or_else(|| {
            let owners: indexmap::IndexSet<_> = state
                .profiles
                .values()
                .map(|p| p.data_id.as_deref().unwrap_or(p.id.as_str()))
                .collect();
            format!(
                "Unnamed Profile {}",
                owners.get_index_of(owner).unwrap_or(0) + 1
            )
        })
}

pub fn sharing_profiles(state: &BrowserState, id: &ProfileId) -> Vec<ProfileId> {
    let Some(data) = data_of(state, id) else {
        return Vec::new();
    };
    state
        .profile_order
        .iter()
        .filter(|other| *other != id && data_of(state, other).as_deref() == Some(data.as_str()))
        .cloned()
        .collect()
}

pub fn shared_with(state: &BrowserState, id: &ProfileId) -> Vec<ProfileId> {
    let others = sharing_profiles(state, id);
    if others.is_empty() {
        return vec![id.clone()];
    }
    state
        .profile_order
        .iter()
        .filter(|other| *other == id || others.contains(other))
        .cloned()
        .collect()
}

pub fn data_sharing_profile_ids(state: &BrowserState) -> Vec<ProfileId> {
    state
        .profile_order
        .iter()
        .filter(|id| !sharing_profiles(state, id).is_empty())
        .cloned()
        .collect()
}

pub fn top_app_siblings(state: &BrowserState, id: &ProfileId) -> Vec<ProfileId> {
    let shares = |profile: &ProfileId| {
        state
            .profiles
            .get(profile)
            .is_some_and(|found| found.share_top_apps)
    };
    if !shares(id) {
        return Vec::new();
    }
    sharing_profiles(state, id)
        .into_iter()
        .filter(|other| shares(other))
        .collect()
}

pub fn list_of(names: &[String], joiner: &str) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [a, b] => format!("{a} {joiner} {b}"),
        [rest @ .., last] => format!("{}, {joiner} {last}", rest.join(", ")),
    }
}

pub fn top_apps_description(state: &BrowserState, id: &ProfileId) -> String {
    let name_of = |profile: &ProfileId| {
        state
            .profiles
            .get(profile)
            .map(|found| found.name.clone())
            .unwrap_or_default()
    };
    let own = !state
        .profiles
        .get(id)
        .is_some_and(|found| found.share_top_apps);
    if own {
        return "Keeps its own Top Apps.".to_owned();
    }
    let siblings: Vec<String> = top_app_siblings(state, id).iter().map(name_of).collect();
    if !siblings.is_empty() {
        return format!(
            "Same Top Apps as {}, one live page each.",
            list_of(&siblings, "and")
        );
    }
    let others: Vec<String> = shared_with(state, id)
        .iter()
        .filter(|other| *other != id)
        .map(name_of)
        .collect();
    format!("Shares once {} does.", list_of(&others, "or"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::ProfilePatch;
    use crate::{Action, BrowserStore, IdGen};

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn lists_read_like_the_old_list_of() {
        assert_eq!(list_of(&names(&["A"]), "and"), "A");
        assert_eq!(list_of(&names(&["A", "B"]), "and"), "A and B");
        assert_eq!(list_of(&names(&["A", "B", "C"]), "or"), "A, B, or C");
    }

    fn three_profiles() -> (BrowserState, ProfileId, ProfileId, ProfileId) {
        let mut state = BrowserState::default();
        let ids: Vec<ProfileId> = ["work", "side", "home"]
            .iter()
            .map(|id| ProfileId::new(*id))
            .collect();
        let profiles = std::sync::Arc::make_mut(&mut state.profiles);
        profiles.clear();
        for (index, id) in ids.iter().enumerate() {
            let mut profile = crate::profiles::Profile::new(
                id.clone(),
                ["Work", "Side", "Home"][index],
                ardia_theme::ProfileColor::Plum,
                0,
            );
            profile.data_id = (index == 1).then(|| "work".to_owned());
            profiles.insert(id.clone(), std::sync::Arc::new(profile));
        }
        state.profile_order = std::sync::Arc::new(ids.clone());
        (state, ids[0].clone(), ids[1].clone(), ids[2].clone())
    }

    #[test]
    fn spaces_use_local_names_and_leave_sync_keys_alone() {
        let (mut state, work, side, home) = three_profiles();
        assert!(!state.settings.spaces_enabled);
        for key in ["spacesEnabled", "localProfileNames"] {
            let info = crate::settings::Settings::info(key).unwrap();
            assert!(!info.synced && !info.config_file);
        }
        assert!(owns_shared_data(&state, &work));
        assert!(!owns_shared_data(&state, &side));
        assert!(!can_delete_space(&state, &work));
        assert!(can_delete_space(&state, &side));
        assert!(!can_delete_space(&state, &home));
        let settings = std::sync::Arc::make_mut(&mut state.settings);
        settings
            .local_profile_names
            .insert("work".into(), "Personal".into());
        assert_eq!(
            local_name(&state, &data_of(&state, &side).unwrap()),
            "Personal"
        );
        assert_eq!(local_name(&state, home.as_str()), "Unnamed Profile 2");
        assert_eq!(state.profiles[&work].name, "Work");
    }

    #[test]
    fn moving_the_parent_preserves_its_folder_and_recovers_its_name() {
        use crate::persistence::{
            DataDir, Limits, profile_config, session::session_from_doc, written::Written,
        };
        let (mut initial, owner, side, work) = three_profiles();
        let settings = std::sync::Arc::make_mut(&mut initial.settings);
        settings.spaces_enabled = true;
        settings
            .local_profile_names
            .insert(owner.to_string(), "Personal".into());
        let store = BrowserStore::in_memory(initial, IdGen::new(1));
        let move_to_work = |id| {
            store
                .dispatch(Action::MoveSpace(id, Destination::Existing(work.clone())))
                .unwrap()
        };
        move_to_work(owner.clone());
        let state = store.snapshot();
        assert_eq!(state.profiles.len(), 3);
        assert!(!can_delete_profile(&state, &work));
        assert!(
            store
                .dispatch(Action::DeleteProfile {
                    profile: owner.clone()
                })
                .is_err()
        );
        assert_eq!(state.engine_profile(&side), owner.to_string());
        let root = tempfile::tempdir().unwrap();
        let dir = DataDir::new(root.path());
        let save = || profile_config::save(&dir, &state, &mut Written::default()).unwrap();
        let read = || {
            dir.read_json("profiles.json", Limits::CONFIG)
                .unwrap()
                .unwrap()
        };
        save();
        assert_eq!(read()["profiles"][owner.as_str()]["parent"], side.as_str());
        assert_eq!(read()["profiles"][work.as_str()]["parent"], work.as_str());
        let (mut data, _) = session_from_doc(
            state.to_session_value().as_object().unwrap().clone(),
            Default::default(),
        );
        data.settings
            .local_profile_names
            .insert(owner.to_string(), "Stale".into());
        data.profiles.get_mut(&owner).unwrap().data_id = None;
        data.settings.spaces_enabled = false;
        profile_config::restore(&dir, &mut data);
        assert_eq!(data.profiles[&owner].data_id, None);
        data.settings.spaces_enabled = true;
        profile_config::restore(&dir, &mut data);
        assert_eq!(
            data.profiles[&owner].data_id.as_deref(),
            Some(work.as_str())
        );
        assert_eq!(
            data.settings.local_profile_names[owner.as_str()],
            "Personal"
        );
        dir.write_atomic("profiles.json", br#"{"version":2}"#)
            .unwrap();
        save();
        assert_eq!(read()["version"], 2);
        move_to_work(side);
        let after = store.snapshot();
        assert_eq!(after.profiles.len(), 4);
        assert!(representative(&after, owner.as_str()).is_some());
    }

    #[test]
    fn an_enabled_legacy_session_seeds_profiles_without_an_edit() {
        let (mut state, _, _, _) = three_profiles();
        std::sync::Arc::make_mut(&mut state.settings).spaces_enabled = true;
        let root = tempfile::tempdir().unwrap();
        let dir = crate::DataDir::new(root.path());
        dir.write_atomic("session.json", state.session_json().as_bytes())
            .unwrap();
        let (store, _) = BrowserStore::open(dir.clone(), Default::default()).unwrap();
        assert!(store.flush(std::time::Duration::from_secs(5)));
        assert!(dir.exists("profiles.json"));
    }

    #[test]
    fn spaces_seed_the_profile_file_and_leave_it_alone_while_disabled() {
        use crate::{DataDir, settings::SettingsPatch};
        let (state, work, side, home) = three_profiles();
        let root = tempfile::tempdir().unwrap();
        let dir = DataDir::new(root.path());
        dir.write_atomic("session.json", state.session_json().as_bytes())
            .unwrap();
        let (store, _) = BrowserStore::open(dir, Default::default()).unwrap();
        let toggle = |enabled: bool| {
            store
                .dispatch(Action::UpdateSettings {
                    patch: SettingsPatch::new().set("spacesEnabled", enabled),
                    from_sync: false,
                })
                .unwrap();
            assert!(store.flush(std::time::Duration::from_secs(5)));
        };
        let file = root.path().join("profiles.json");
        assert!(!file.exists());
        toggle(true);
        let read = || std::fs::read(&file).unwrap();
        let original = read();
        let value: serde_json::Value = serde_json::from_slice(&original).unwrap();
        assert_eq!(
            value["profiles"][work.as_str()]["spaces"],
            serde_json::json!(["work", "side"])
        );
        toggle(false);
        store
            .dispatch(Action::UpdateSettings {
                patch: SettingsPatch::new()
                    .set("localProfileNames", serde_json::json!({"work":"Stale"})),
                from_sync: false,
            })
            .unwrap();
        assert!(store.flush(std::time::Duration::from_secs(5)));
        assert_eq!(read(), original);
        toggle(true);
        assert!(
            !store
                .snapshot()
                .settings
                .local_profile_names
                .contains_key("work")
        );
        store
            .dispatch(Action::MoveSpace(
                side.clone(),
                Destination::Existing(home.clone()),
            ))
            .unwrap();
        assert!(store.flush(std::time::Duration::from_secs(5)));
        let value: serde_json::Value = serde_json::from_slice(&read()).unwrap();
        assert!(
            value["profiles"][home.as_str()]["spaces"]
                .as_array()
                .unwrap()
                .contains(&serde_json::json!(side))
        );
        let mirror: serde_json::Value =
            serde_json::from_slice(&std::fs::read(root.path().join("session.json")).unwrap())
                .unwrap();
        assert_eq!(mirror["profiles"][side.as_str()]["dataId"], home.as_str());
    }

    #[test]
    fn sharing_follows_the_data_id() {
        let (state, work, side, home) = three_profiles();
        assert_eq!(sharing_profiles(&state, &work), vec![side.clone()]);
        assert_eq!(shared_with(&state, &side), vec![work.clone(), side.clone()]);
        assert_eq!(shared_with(&state, &home), vec![home.clone()]);
        assert_eq!(data_sharing_profile_ids(&state), vec![work, side]);
    }

    #[test]
    fn top_apps_descriptions_match_the_old_copy() {
        let (state, work, side, _) = three_profiles();
        assert_eq!(
            top_apps_description(&state, &work),
            "Keeps its own Top Apps."
        );
        let store = BrowserStore::in_memory(state, IdGen::with_launch("t"));
        store
            .dispatch(Action::UpdateProfile {
                profile: work.clone(),
                patch: ProfilePatch {
                    share_top_apps: Some(true),
                    ..ProfilePatch::default()
                },
            })
            .unwrap();
        let state = store.snapshot();
        assert_eq!(
            top_apps_description(&state, &work),
            "Shares once Side does."
        );
        store
            .dispatch(Action::UpdateProfile {
                profile: side.clone(),
                patch: ProfilePatch {
                    share_top_apps: Some(true),
                    ..ProfilePatch::default()
                },
            })
            .unwrap();
        let state = store.snapshot();
        assert_eq!(
            top_apps_description(&state, &work),
            "Same Top Apps as Side, one live page each."
        );
        assert_eq!(top_app_siblings(&state, &side), vec![work]);
    }
}
