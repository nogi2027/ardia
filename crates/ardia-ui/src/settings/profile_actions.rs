use super::*;
use ardia_state::{
    ProfileId,
    profile_circles::{Destination, can_delete_profile, data_of, local_name, shared_with},
    settings::SettingsPatch,
};

pub(super) enum ProfileEdit {
    Rename(String),
    Create,
    Move,
}

pub(super) fn menu_titles(spaces: bool) -> (&'static str, &'static str, &'static str) {
    if spaces {
        ("Show Space Details", "Make Default Space", "Delete Space…")
    } else {
        (
            "Show Profile Details",
            "Make Default Profile",
            "Delete Profile…",
        )
    }
}

impl SettingsWindowView {
    pub(super) fn open_rename(
        &mut self,
        profile: ardia_state::ProfileId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = self.rename_text(&profile);
        self.rename_sheet = Some(profile);
        self.rename_input
            .update(cx, |input, cx| input.set_text(name, true, cx));
        cx.defer_in(window, |view, window, cx| {
            crate::primitives::text_input::focus_input(&view.rename_input, window, cx);
        });
        cx.notify();
    }

    pub(super) fn rename_text(&self, profile: &ProfileId) -> String {
        match &self.profile_edit {
            Some(ProfileEdit::Rename(owner)) => local_name(&self.state, owner),
            Some(_) => String::new(),
            None => self
                .state
                .profiles
                .get(profile)
                .map(|p| p.name.clone())
                .unwrap_or_default(),
        }
    }

    pub(super) fn identity_command(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.state.settings.spaces_enabled {
            return false;
        }
        let Some(profile) = panes::selected_profile(self) else {
            return false;
        };
        self.profile_edit = match id {
            "settings:resetIdentity" | "settings:deleteIdentity" => {
                self.confirm_identity_change(profile, id == "settings:deleteIdentity", window, cx);
                return true;
            }
            "settings:renameIdentity" => data_of(&self.state, &profile).map(ProfileEdit::Rename),
            "settings:createIdentity" => Some(ProfileEdit::Create),
            "settings:createIdentityHere" => Some(ProfileEdit::Move),
            _ => return false,
        };
        self.open_rename(profile, window, cx);
        true
    }

    fn confirm_identity_change(
        &self,
        profile: ProfileId,
        delete: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(owner) = data_of(&self.state, &profile) else {
            return;
        };
        let name = local_name(&self.state, &owner);
        let mut spaces = shared_with(&self.state, &profile);
        if delete && !can_delete_profile(&self.state, &profile) {
            return;
        }
        let names = spaces
            .iter()
            .map(|id| self.state.profiles[id].name.clone())
            .collect::<Vec<_>>()
            .join(", ");
        let verb = if delete { "Delete" } else { "Reset" };
        let question = crate::host::Confirmation {
            title: format!("{verb} “{name}”?"),
            message: if delete {
                format!(
                    "Permanently delete this profile, its browsing data, and these Spaces and their tabs? {names}"
                )
            } else {
                format!(
                    "Clear history, cookies and site data for {names}? You’ll be signed out. Tabs, bookmarks, saved passwords and extensions stay."
                )
            },
            confirm: format!("{verb} Profile"),
            destructive: true,
        };
        let answer = self.host.confirm_attached(window, cx, question);
        let host = self.host.clone();
        cx.spawn_in(window, async move |_, cx| {
            if !answer.await.unwrap_or(false) {
                return;
            }
            let state = host.store().snapshot();
            if data_of(&state, &profile).as_ref() != Some(&owner)
                || shared_with(&state, &profile) != spaces
            {
                return;
            }
            if delete {
                if !can_delete_profile(&state, &profile) {
                    return;
                }
                spaces.sort_by_key(|id| id.as_str() == owner);
                for profile in spaces {
                    host.dispatch(Action::DeleteProfile { profile });
                }
            } else {
                let cleared = host
                    .clear_browsing_data(
                        profile,
                        crate::host::ClearBrowsingData {
                            history: true,
                            site_data: true,
                            since: None,
                            started_at: ardia_state::store::now_ms(),
                        },
                    )
                    .await;
                if cleared != Ok(true) && let Ok(shown) = cx.update(|window, cx| {
                    window.prompt(gpui::PromptLevel::Critical, &format!("Couldn’t finish resetting “{name}”"), Some("Some history or site data may remain. Open a Space in this profile and try again."), &["OK"], cx)
                }) {
                    let _ = shown.await;
                }
            }
        })
        .detach();
    }

    pub(super) fn rename_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(profile) = self.rename_sheet.clone() else {
            return;
        };
        let name = self.rename_input.read(cx).text().trim().to_owned();
        if name.is_empty() {
            return;
        }
        let owner = match self.profile_edit.take() {
            Some(ProfileEdit::Move) => {
                self.host
                    .dispatch(Action::MoveSpace(profile, Destination::New(name.clone())));
                None
            }
            Some(ProfileEdit::Create) => {
                let new = self.host.store().ids().profile();
                self.host.dispatch(Action::CreateProfileAs {
                    id: new.clone(),
                    name: "New Space".into(),
                    color: None,
                    icon: None,
                });
                if !self.host.store().snapshot().profiles.contains_key(&new) {
                    return;
                }
                self.profile = Some(new.clone());
                Some(new.to_string())
            }
            Some(ProfileEdit::Rename(owner)) => {
                data_of(&self.state, &profile).filter(|current| *current == owner)
            }
            None => {
                self.host.dispatch(rename_action(profile, name.clone()));
                self.profile_name_for = None;
                None
            }
        };
        if let Some(owner) = owner {
            let state = self.host.store().snapshot();
            let mut names = state.settings.local_profile_names.clone();
            names.insert(owner, name);
            self.host.dispatch(panes::update_settings(
                SettingsPatch::new().set("localProfileNames", names),
            ));
        }
        self.close_sheets(window, cx);
    }
}
