use super::*;
use crate::settings::panes;

fn choice(label: String, checked: bool, msg: Msg) -> panes::PopupItem {
    panes::PopupItem {
        value: None,
        label: label.into(),
        checked,
        verbatim: true,
        msgs: vec![msg],
    }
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
                Msg::Command(format!("settings:assignIdentity:{}", group.profile_ids[0]).into()),
            )
        })
        .collect::<Vec<_>>();
    items.push(choice(
        crate::i18n::t("New Profile…").to_string(),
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
    let mode = if found.top_apps == ardia_state::profiles::TopAppSharing::All {
        "All"
    } else if found.share_top_apps() {
        "Profile"
    } else {
        "None"
    };
    let choices = ["None", "Profile", "All"]
        .into_iter()
        .map(|label| {
            choice(
                crate::i18n::t(label).to_string(),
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
        extra_row(
            &view.look.p,
            "space-profile".into(),
            None,
            crate::i18n::t("Profile").into(),
            Some(crate::i18n::t(switching).to_string()),
            Some(select),
        ),
        extra_row(
            &view.look.p,
            "space-sharing".into(),
            None,
            crate::i18n::t("Share Top Apps with").into(),
            Some(crate::i18n::t(detail).to_string()),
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
                Msg::Store(Action::UpdateSettings {
                    patch: ardia_state::settings::SettingsPatch::new()
                        .set("localProfileIcons", icons),
                    from_sync: false,
                }),
            )
        })
        .collect();
    let select = panes::popup(view, "identity-icon", icon_title(icon), 140., false, items);
    vec![
        extra_row(
            &view.look.p,
            "identity-icon".into(),
            None,
            crate::i18n::t("Profile icon").into(),
            None,
            Some(select),
        ),
        extra_row(
            &view.look.p,
            "identity-spaces".into(),
            None,
            crate::i18n::t("Spaces").into(),
            Some(list_of(&names, "and")),
            None,
        ),
        extra_row(
            &view.look.p,
            "identity-actions".into(),
            None,
            crate::i18n::t("Profile data").into(),
            None,
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::M))
                    .child(
                        PushButton::new("reset-identity", "Reset…", &view.look.p).on_click(
                            view.emit
                                .click(Msg::Command("settings:resetIdentity".into())),
                        ),
                    )
                    .child(
                        PushButton::new("delete-identity", "Delete…", &view.look.p)
                            .disabled(!profile_circles::can_delete_profile(state, &id))
                            .on_click(
                                view.emit
                                    .click(Msg::Command("settings:deleteIdentity".into())),
                            ),
                    )
                    .into_any_element(),
            ),
        ),
    ]
}

pub fn shared_data_rows(view: &SettingsWindowView) -> Vec<AnyElement> {
    let p = view.look.p;
    let Some(profile) = selected_profile(view) else {
        return Vec::new();
    };
    let shared = profile_circles::shared_with(&view.state, &profile);
    if shared.len() < 2 {
        return Vec::new();
    }
    let profiles: Vec<&Arc<Profile>> = shared
        .iter()
        .filter_map(|id| view.state.profile(id.as_str()))
        .collect();
    let names: Vec<String> = profiles.iter().map(|found| found.name.clone()).collect();
    let colors: Vec<Hsla> = profiles
        .iter()
        .map(|found| hsla(ardia_theme::profile_accent(found.look())))
        .collect();
    vec![extra_row(
        &p,
        "profile-shared-data".to_owned(),
        Some(color_stack(&colors, p.dark)),
        SharedString::new_static(crate::i18n::t("Shared data")),
        Some(crate::i18n::tf(
            "{profiles} share cookies, passwords, extensions, bookmarks and history. Each keeps its own tabs.",
            &[("profiles", &list_of(&names, "and"))],
        )),
        None,
    )]
}
