use super::*;
use ardia_state::profile_circles::Destination;

impl SettingsWindowView {
    fn empty_space(host: &Arc<dyn crate::host::UiHost>) -> Option<ardia_state::ProfileId> {
        let before = host.store().snapshot();
        host.dispatch(Action::CreateProfile {
            name: "New Space".into(),
            color: None,
            icon: None,
        });
        host.store()
            .snapshot()
            .profile_order
            .iter()
            .find(|id| !before.profiles.contains_key(*id))
            .cloned()
    }

    pub(super) fn open_rename(
        &mut self,
        profile: ardia_state::ProfileId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = if self.creating_identity.is_some() {
            String::new()
        } else if let Some(owner) = &self.rename_owner {
            ardia_state::profile_circles::local_name(&self.state, owner)
        } else {
            self.state
                .profile(profile.as_str())
                .map(|p| p.name.clone())
                .unwrap_or_default()
        };
        self.rename_sheet = Some(profile);
        self.rename_input
            .update(cx, |input, cx| input.set_text(name, true, cx));
        cx.defer_in(window, |view, window, cx| {
            crate::primitives::text_input::focus_input(&view.rename_input, window, cx);
        });
        cx.notify();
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
        match id {
            "settings:resetIdentity" | "settings:deleteIdentity" => {
                self.confirm_identity_change(id.ends_with("deleteIdentity"), window, cx)
            }
            "settings:renameIdentity" => {
                self.rename_owner = ardia_state::profile_circles::data_of(&self.state, &profile);
                self.open_rename(profile, window, cx);
            }
            "settings:createIdentity" | "settings:createIdentityHere" => {
                self.creating_identity = Some(id.ends_with("Here"));
                self.open_rename(profile, window, cx);
            }
            _ => return false,
        }
        true
    }

    fn confirm_identity_change(&self, delete: bool, window: &mut Window, cx: &mut Context<Self>) {
        use ardia_state::profile_circles::{can_delete_profile, data_of, local_name, shared_with};
        let Some(profile) = panes::selected_profile(self) else {
            return;
        };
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
                if !can_delete_profile(&state,&profile) {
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
                    window.prompt(gpui::PromptLevel::Critical, &format!("Couldn’t finish resetting “{name}”"), Some("Some history or site data may remain. Open a Space in this profile and try again."), &["OK"],cx)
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
        if let Some(here) = self.creating_identity {
            if name.is_empty() {
                return;
            }
            if here {
                self.host
                    .dispatch(Action::MoveSpace(profile, Destination::New(name)));
                self.close_sheets(window, cx);
                return;
            }
            let Some(new) = Self::empty_space(&self.host) else {
                return;
            };
            let mut names = self
                .host
                .store()
                .snapshot()
                .settings
                .local_profile_names
                .clone();
            names.insert(new.to_string(), name);
            self.host.dispatch(Action::UpdateSettings {
                patch: ardia_state::settings::SettingsPatch::new().set("localProfileNames", names),
                from_sync: false,
            });
            self.profile = Some(new);
        } else if let Some(owner) = self.rename_owner.take() {
            if !name.is_empty()
                && ardia_state::profile_circles::data_of(&self.state, &profile).as_ref()
                    == Some(&owner)
            {
                let mut names = self.state.settings.local_profile_names.clone();
                names.insert(owner, name);
                self.host.dispatch(Action::UpdateSettings {
                    patch: ardia_state::settings::SettingsPatch::new()
                        .set("localProfileNames", names),
                    from_sync: false,
                });
            }
        } else if !name.is_empty() {
            self.host.dispatch(Action::UpdateProfile {
                profile,
                patch: ardia_state::ProfilePatch {
                    name: Some(name),
                    ..ardia_state::ProfilePatch::default()
                },
            });
            self.profile_name_for = None;
        }
        self.close_sheets(window, cx);
    }
}
