use super::{DataDir, Limits, session::SessionData, written::Written};
use crate::{BrowserState, ProfileId, profile_circles};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const FILE: &str = "profiles.json";

#[derive(Serialize, Deserialize)]
struct Config {
    version: u32,
    profiles: BTreeMap<String, Group>,
}

#[derive(Serialize, Deserialize)]
struct Group {
    parent: ProfileId,
    spaces: Vec<ProfileId>,
    name: Option<String>,
    icon: Option<String>,
}

pub(super) fn infer_containers(data: &mut SessionData, missing: bool) {
    if !missing {
        return;
    }
    data.settings.containers_enabled = data.profiles.values().any(|p| {
        !p.containers.is_empty() && p.containers != crate::profiles::default_containers(&p.id)
    }) || data.tabs.values().any(|t| t.container_id.is_some())
        || data.closed.snapshots().any(|t| t.container_id.is_some())
        || data
            .parked_pins
            .values()
            .any(|park| park.tabs.iter().any(|t| t.snapshot.container_id.is_some()));
}

pub(crate) fn restore(dir: &DataDir, data: &mut SessionData) {
    if !data.settings.spaces_enabled {
        return;
    }
    let Ok(Some(value)) = dir.read_json(FILE, Limits::CONFIG) else {
        return;
    };
    let Ok(config) = serde_json::from_value::<Config>(value) else {
        return;
    };
    if config.version != 1 {
        return;
    }
    for (key, group) in config.profiles {
        if !group.spaces.contains(&group.parent)
            || !group.spaces.iter().any(|id| {
                data.profiles
                    .get(id)
                    .is_some_and(|p| p.data_id.as_deref().unwrap_or(id.as_str()) == key)
            })
        {
            continue;
        }
        if data.settings.local_profile_names.contains_key(&key) {
            continue;
        }
        if let Some(name) = group.name.filter(|n| !n.trim().is_empty()) {
            data.settings
                .local_profile_names
                .entry(key.clone())
                .or_insert(name);
        }
        if let Some(icon) = group.icon {
            data.settings.local_profile_icons.entry(key).or_insert(icon);
        }
    }
}

pub(crate) fn save(
    dir: &DataDir,
    state: &BrowserState,
    written: &mut Written,
) -> Result<(), String> {
    if !state.settings.spaces_enabled {
        return Ok(());
    }
    let mut profiles = BTreeMap::new();
    for id in state.profile_order.iter() {
        let Some(key) = profile_circles::data_of(state, id) else {
            continue;
        };
        let group = profiles.entry(key.clone()).or_insert_with(|| Group {
            parent: id.clone(),
            spaces: Vec::new(),
            name: state.settings.local_profile_names.get(&key).cloned(),
            icon: state.settings.local_profile_icons.get(&key).cloned(),
        });
        if id.as_str() == key {
            group.parent = id.clone();
        }
        group.spaces.push(id.clone());
    }
    let bytes = serde_json::to_vec(&Config {
        version: 1,
        profiles,
    })
    .map_err(|e| e.to_string())?;
    if !written.holds(&bytes) {
        if let Ok(Some(old)) = dir.read_json(FILE, Limits::CONFIG)
            && old["version"].as_u64().is_some_and(|v| v > 1)
        {
            return Ok(());
        }
        dir.write_atomic(FILE, &bytes)
            .map_err(|e| format!("profile configuration: {e}"))?;
        written.wrote(&bytes);
    }
    Ok(())
}

#[test]
fn moving_the_parent_preserves_its_folder_and_recovers_its_name() {
    use crate::profile_circles::Destination;
    use crate::{
        Action, BrowserStore, IdGen, persistence::session::session_from_doc,
        settings::SettingsPatch,
    };
    let store = BrowserStore::in_memory(
        BrowserState::from_session(SessionData::default(), 0),
        IdGen::new(1),
    );
    let create = |name: &str| {
        store
            .dispatch(Action::CreateProfile {
                name: name.into(),
                color: None,
                icon: None,
            })
            .unwrap()
            .profile
            .unwrap()
    };
    let home = store.snapshot().profile_order[0].clone();
    let side = create("Side");
    let work = create("Work");
    store
        .dispatch(Action::ShareProfileData {
            profile: side.clone(),
            with: home.clone(),
        })
        .unwrap();
    store
        .dispatch(Action::UpdateSettings {
            patch: SettingsPatch::new().set("spacesEnabled", true).set(
                "localProfileNames",
                serde_json::json!({home.as_str():"Personal"}),
            ),
            from_sync: false,
        })
        .unwrap();
    store
        .dispatch(Action::MoveSpace(
            home.clone(),
            Destination::Existing(work.clone()),
        ))
        .unwrap();
    let state = store.snapshot();
    assert_eq!(state.profiles.len(), 3);
    assert!(!profile_circles::can_delete_profile(&state, &work));
    assert!(
        store
            .dispatch(Action::DeleteProfile {
                profile: home.clone()
            })
            .is_err()
    );
    assert_eq!(state.engine_profile(&side), "");
    let root = tempfile::tempdir().unwrap();
    let dir = DataDir::new(root.path());
    save(&dir, &state, &mut Written::default()).unwrap();
    let file = dir.read_json(FILE, Limits::CONFIG).unwrap().unwrap();
    assert_eq!(file["profiles"][home.as_str()]["parent"], side.as_str());
    assert_eq!(file["profiles"][work.as_str()]["parent"], work.as_str());
    let (mut data, _) = session_from_doc(
        state.to_session_value().as_object().unwrap().clone(),
        Default::default(),
    );
    data.settings.local_profile_names.clear();
    restore(&dir, &mut data);
    assert_eq!(data.settings.local_profile_names[home.as_str()], "Personal");
    dir.write_atomic(FILE, br#"{"version":2}"#).unwrap();
    save(&dir, &state, &mut Written::default()).unwrap();
    assert_eq!(
        dir.read_json(FILE, Limits::CONFIG).unwrap().unwrap()["version"],
        2
    );
    store
        .dispatch(Action::MoveSpace(side, Destination::Existing(work)))
        .unwrap();
    let after = store.snapshot();
    assert_eq!(after.profiles.len(), 4);
    assert!(profile_circles::representative(&after, home.as_str()).is_some());
}
