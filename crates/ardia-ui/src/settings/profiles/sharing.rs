use super::*;
use crate::i18n::t;
use crate::settings::panes;
use ardia_state::settings::SettingsPatch;

fn choice(label: String, checked: bool, msg: Msg) -> panes::PopupItem {
    panes::PopupItem {
        value: None,
        label: label.into(),
        checked,
        verbatim: true,
        msgs: vec![msg],
    }
}

fn row(
    view: &SettingsWindowView,
    id: &str,
    title: &'static str,
    detail: Option<String>,
    control: Option<AnyElement>,
) -> AnyElement {
    extra_row(
        &view.look.p,
        id.into(),
        None,
        t(title).into(),
        detail,
        control,
    )
}

pub fn space_rows(view: &SettingsWindowView) -> Vec<AnyElement> {
    let Some(id) = selected_profile(view) else {
        return Vec::new();
    };
    let state = &view.state;
    let owner = profile_circles::data_of(state, &id).unwrap();
    let mut items = crate::profiles::data_groups(state)
        .into_iter()
        .map(|group| {
            choice(
                profile_circles::local_name(state, &group.data_id),
                group.data_id == owner,
                Msg::Store(Action::MoveSpace(
                    id.clone(),
                    profile_circles::Destination::Existing(group.profile_ids[0].clone()),
                )),
            )
        })
        .collect::<Vec<_>>();
    items.push(choice(
        t("New Profile…").to_string(),
        false,
        Msg::Command("settings:createIdentityHere".into()),
    ));
    let select = panes::popup(
        view,
        "space-profile",
        profile_circles::local_name(state, &owner),
        140.,
        false,
        items,
    );
    let found = &state.profiles[&id];
    let mode = if found.global_top_apps() {
        "All"
    } else if found.share_top_apps {
        "Profile"
    } else {
        "None"
    };
    let choices = ["None", "Profile", "All"]
        .into_iter()
        .map(|label| {
            choice(
                t(label).to_string(),
                label == mode,
                Msg::Store(Action::UpdateProfile {
                    profile: id.clone(),
                    patch: ardia_state::ProfilePatch {
                        share_top_apps: Some(label == "Profile"),
                        global_top_apps: Some(label == "All"),
                        ..Default::default()
                    },
                }),
            )
        })
        .collect();
    let sharing = panes::popup(view, "space-sharing", mode, 140., false, choices);
    let switching = if profile_circles::sharing_profiles(state, &id).is_empty() {
        "Switching reloads tabs and leaves an empty Space in the old profile."
    } else {
        "Switching reloads tabs using the new profile’s sign-ins."
    };
    let detail = match mode {
        "Profile" => "Shares shortcuts with other participating Spaces in this profile.",
        "All" => "Shares shortcuts across all Spaces that choose All. Sign-ins stay separate.",
        _ => "Only this Space uses these Top Apps.",
    };
    vec![
        row(
            view,
            "space-profile",
            "Profile",
            Some(t(switching).into()),
            Some(select),
        ),
        row(
            view,
            "space-sharing",
            "Share Top Apps with",
            Some(t(detail).into()),
            Some(sharing),
        ),
    ]
}

pub fn identity_rows(view: &SettingsWindowView) -> Vec<AnyElement> {
    let Some(id) = selected_profile(view) else {
        return Vec::new();
    };
    let state = &view.state;
    let owner = profile_circles::data_of(state, &id).unwrap();
    let names = profile_circles::shared_with(state, &id)
        .iter()
        .map(|key| state.profiles[key].name.clone())
        .collect::<Vec<_>>();
    let icon = state
        .settings
        .local_profile_icons
        .get(&owner)
        .map(String::as_str);
    let items = std::iter::once(None)
        .chain(
            PROFILE_SYMBOLS
                .iter()
                .map(|s| Some(format!("symbol:{}", s.name))),
        )
        .map(|candidate| {
            let mut icons = state.settings.local_profile_icons.clone();
            if let Some(symbol) = &candidate {
                icons.insert(owner.clone(), symbol.clone());
            } else {
                icons.shift_remove(&owner);
            }
            choice(
                icon_title(candidate.as_deref()),
                candidate.as_deref() == icon,
                panes::patch(SettingsPatch::new().set("localProfileIcons", icons)),
            )
        })
        .collect();
    let select = panes::popup(view, "identity-icon", icon_title(icon), 140., false, items);
    let action = |key: &'static str, title: &'static str, command: &'static str| {
        PushButton::new(key, title, &view.look.p)
            .on_click(view.emit.click(Msg::Command(command.into())))
    };
    let actions = div()
        .flex()
        .items_center()
        .gap(px(space::M))
        .child(action("reset-identity", "Reset…", "settings:resetIdentity"))
        .child(
            action("delete-identity", "Delete…", "settings:deleteIdentity")
                .disabled(!profile_circles::can_delete_profile(state, &id)),
        );
    let spaces = list_of(&names, "and");
    vec![
        row(view, "identity-icon", "Profile icon", None, Some(select)),
        row(view, "identity-spaces", "Spaces", Some(spaces), None),
        row(
            view,
            "identity-actions",
            "Profile data",
            None,
            Some(actions.into_any_element()),
        ),
    ]
}

pub(super) fn identity_pills(
    view: &SettingsWindowView,
    selected: &mut Option<ProfileId>,
) -> Vec<Arc<Profile>> {
    crate::profiles::data_groups(&view.state)
        .into_iter()
        .map(|group| {
            let id = &group.profile_ids[0];
            if selected
                .as_ref()
                .is_some_and(|key| group.profile_ids.contains(key))
            {
                *selected = Some(id.clone());
            }
            let mut pill = view.state.profiles[id].as_ref().clone();
            pill.name = profile_circles::local_name(&view.state, &group.data_id);
            pill.icon = view
                .state
                .settings
                .local_profile_icons
                .get(&group.data_id)
                .cloned();
            pill.switcher_dot = false;
            Arc::new(pill)
        })
        .collect()
}

pub fn description(view: &SettingsWindowView, id: &str) -> Option<String> {
    let state = &view.state;
    let profile = selected_profile(view)?;
    let sharing = profile_circles::shared_with(state, &profile).len() > 1;
    match id {
        "profiles.icon" => state
            .profile(profile.as_str())?
            .icon
            .as_deref()
            .map(|icon| icon_title(Some(icon))),
        "profiles.syncThisProfile" if sharing => Some(
            "Its tabs sync here; the data it shares syncs with the profile that owns it."
                .to_owned(),
        ),
        "profiles.clearBrowsingData" => Some(if sharing {
            "History, cookies, site data and cached files, for every profile that shares them."
                .to_owned()
        } else {
            "History, cookies, site data and cached files for this profile.".to_owned()
        }),
        "profiles.deleteProfile" if state.settings.spaces_enabled => Some(
            if state.profile_order.len() <= 1 {
                "You can't delete your only Space."
            } else if profile_circles::owns_shared_data(state, &profile) {
                "Other Spaces depend on this Space for their browsing data. Remove them first."
            } else if sharing {
                "Removes this Space and its tabs. Your profile stays."
            } else {
                "This is the last Space in this profile. To remove both, go to Profiles."
            }
            .to_owned(),
        ),
        "profiles.deleteProfile" => Some(if state.profile_order.len() <= 1 {
            "You can't delete your only profile.".to_owned()
        } else if sharing {
            "Removes its tabs. The data it shares stays.".to_owned()
        } else {
            "Removes its tabs, history, bookmarks and site data.".to_owned()
        }),
        "profiles.shareTopApps" => Some(
            if profile_circles::data_sharing_profile_ids(state).is_empty() {
                "For profiles that share data with another. None do yet.".to_owned()
            } else {
                "For profiles that share data: the same Top Apps, one live page each.".to_owned()
            },
        ),
        _ => None,
    }
}
