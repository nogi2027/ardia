use super::*;

pub fn title_of(view: &SettingsWindowView, row: &Row) -> SharedString {
    rows::shown_keys(match (row.id, view.state.settings.spaces_enabled) {
        ("profiles.spacesFollowAppearance", true) => "Space colors follow the theme",
        ("profiles.mouseButtonsSwitchProfiles", true) => {
            "Switch Spaces with the mouse’s back and forward buttons"
        }
        ("profiles.name", true) => "Space name",
        ("profiles.defaultProfile", true) => "Default Space",
        ("profiles.deleteProfile", true) => "Delete Space",
        ("profiles.syncThisProfile", true) => "Sync this Space",
        ("profiles.showProfileDots", true) => "Show the Space switcher in the sidebar",
        ("general.version", _) => return crate::settings::updates::version_title(view),
        _ => row.title,
    })
}

pub fn rename_sheet(view: &SettingsWindowView) -> AnyElement {
    use crate::primitives::sheets::{Dialog, dialog_actions, dialog_title};
    use crate::primitives::tokens::SheetSize;
    let p = view.look.p;
    use crate::settings::profile_actions::ProfileEdit;
    let (title, confirm) = match &view.profile_edit {
        Some(ProfileEdit::Create | ProfileEdit::Move) => ("New Profile", "Create"),
        None if view.state.settings.spaces_enabled => ("Rename Space", "Rename"),
        _ => ("Rename Profile", "Rename"),
    };
    Dialog::sheet("rename-sheet", SheetSize::S, &p)
        .on_dismiss(view.emit.dismiss(Msg::Command(SharedString::new_static(
            "settings:sheetClose",
        ))))
        .child(dialog_title(title, None, None, &p))
        .child(
            crate::primitives::controls::text_field(&view.rename_input, &p, false)
                .debug_selector(|| "rename-field".into())
                .mt(px(space::L)),
        )
        .child(dialog_actions(
            None,
            None,
            [
                PushButton::new("rename-cancel", "Cancel", &p)
                    .on_click(view.emit.click(Msg::Command(SharedString::new_static(
                        "settings:sheetClose",
                    ))))
                    .into_any_element(),
                div()
                    .debug_selector(|| "rename-save".into())
                    .child(
                        PushButton::new("rename-save", confirm, &p)
                            .kind(ButtonKind::Primary)
                            .on_click(view.emit.click(Msg::Command(SharedString::new_static(
                                "settings:renameSave",
                            )))),
                    )
                    .into_any_element(),
            ],
            &p,
        ))
        .into_any_element()
}
