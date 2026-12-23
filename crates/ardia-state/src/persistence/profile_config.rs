use super::{DataDir, Limits, session::SessionData, written::Written};
use crate::{
    BrowserState, ProfileId, profile_circles,
    profiles::{Container, Profile},
    settings::Settings,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

pub(crate) const FILE: &str = "profiles.json";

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
    #[serde(default)]
    containers: Option<Vec<Container>>,
    #[serde(default)]
    top_apps: BTreeMap<String, String>,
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
    if data.settings.spaces_enabled {
        restore_profiles(dir, &mut data.settings, data.profiles.values_mut());
    }
}

pub(crate) fn enable(dir: &DataDir, state: &mut BrowserState) {
    restore_profiles(
        dir,
        Arc::make_mut(&mut state.settings),
        Arc::make_mut(&mut state.profiles)
            .values_mut()
            .map(Arc::make_mut),
    );
}

fn restore_profiles<'a>(
    dir: &DataDir,
    settings: &mut Settings,
    profiles: impl Iterator<Item = &'a mut Profile>,
) {
    let Ok(Some(value)) = dir.read_json(FILE, Limits::CONFIG) else {
        return;
    };
    let Ok(config) = serde_json::from_value::<Config>(value) else {
        return;
    };
    if config.version != 1 {
        return;
    }
    let mut spaces: std::collections::HashMap<_, _> = profiles.map(|p| (p.id.clone(), p)).collect();
    let mut seen = std::collections::HashSet::new();
    if config
        .profiles
        .values()
        .any(|g| !g.spaces.contains(&g.parent) || g.spaces.iter().any(|id| !seen.insert(id)))
    {
        return;
    }
    for (key, group) in config.profiles {
        let id = ProfileId::new(&key);
        if id.is_incognito()
            || !spaces.contains_key(&id)
                && !spaces.values().any(|p| p.data_id.as_deref() == Some(&key))
        {
            continue;
        }
        let mut present = false;
        for member in group.spaces {
            let Some(p) = spaces.get_mut(&member) else {
                continue;
            };
            present = true;
            p.data_id = (member != id).then(|| key.clone());
            if let Some(list) = &group.containers {
                p.containers.clone_from(list);
            }
            if let Some(mode) = group.top_apps.get(member.as_str()) {
                p.share_top_apps = mode == "profile";
                p.set_global_top_apps(mode == "all");
            }
        }
        if present {
            for (map, value) in [
                (&mut settings.local_profile_names, group.name),
                (&mut settings.local_profile_icons, group.icon),
            ] {
                if let Some(value) = value.filter(|v| !v.trim().is_empty()) {
                    map.insert(key.clone(), value);
                } else {
                    map.shift_remove(&key);
                }
            }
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
            containers: Some(state.profiles[id].containers.clone()),
            top_apps: BTreeMap::new(),
        });
        let profile = &state.profiles[id];
        let mode = if profile.global_top_apps() {
            "all"
        } else if profile.share_top_apps {
            "profile"
        } else {
            "none"
        };
        group.top_apps.insert(id.to_string(), mode.to_owned());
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
        if let Some(old) = dir
            .read_json(FILE, Limits::CONFIG)
            .map_err(|e| format!("reading profiles: {e}"))?
            && old["version"] != 1
        {
            return Ok(());
        }
        dir.write_atomic(FILE, &bytes)
            .map_err(|e| format!("profile configuration: {e}"))?;
        written.wrote(&bytes);
    }
    Ok(())
}
