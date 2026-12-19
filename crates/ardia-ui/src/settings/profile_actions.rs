use super::*;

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

    pub(super) fn assign_identity(
        &self,
        profile: ardia_state::ProfileId,
        with: ardia_state::ProfileId,
    ) {
        use ardia_state::profile_circles::{data_of, sharing_profiles};
        let state = self.host.store().snapshot();
        if !state.profiles.contains_key(&with)
            || !state.profiles.contains_key(&profile)
            || data_of(&state, &profile) == data_of(&state, &with)
        {
            return;
        }
        if sharing_profiles(&state, &profile).is_empty() {
            let Some(blank) = Self::empty_space(&self.host) else {
                return;
            };
            self.host.dispatch(Action::ShareProfileData {
                profile: blank,
                with: profile.clone(),
            });
        }
        self.host
            .dispatch(Action::ShareProfileData { profile, with });
    }

    pub(super) fn confirm_identity_change(
        &self,
        delete: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use ardia_state::profile_circles::{data_of, local_name, shared_with};
        let Some(profile) = panes::selected_profile(self) else {
            return;
        };
        let Some(owner) = data_of(&self.state, &profile) else {
            return;
        };
        let name = local_name(&self.state, &owner);
        let mut spaces = shared_with(&self.state, &profile);
        if delete && spaces.len() == self.state.profiles.len() {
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
                if spaces.len() == state.profiles.len() {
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

    pub(super) fn on_rename_input(
        &mut self,
        _: &Entity<TextInput>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Submit(_) => self.rename_profile(window, cx),
            InputEvent::Cancel => self.dismiss_top(window, cx),
            _ => {}
        }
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

    pub(super) fn rename_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(profile) = self.rename_sheet.clone() else {
            return;
        };
        let name = self.rename_input.read(cx).text().trim().to_owned();
        if let Some(here) = self.creating_identity {
            if name.is_empty() {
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
            if here {
                self.assign_identity(profile, new);
            } else {
                self.profile = Some(new);
            }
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

    pub(super) fn profile_menu(
        &mut self,
        profile: ardia_state::ProfileId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::host::NativeMenuItem;
        let Some(found) = self.state.profile(profile.as_str()) else {
            return;
        };
        let color = Some(found.color.preset());
        let shares_top_apps =
            (!ardia_state::profile_circles::sharing_profiles(&self.state, &profile).is_empty())
                .then_some(found.share_top_apps());
        let colors = ardia_theme::ProfileColor::ALL
            .into_iter()
            .map(|c| {
                NativeMenuItem::new(&format!("color:{}", c.key()), c.spec().name, "")
                    .swatch(c.spec().swatch.to_u32() >> 8)
                    .checked(color == Some(c))
            })
            .collect();
        let is_default = self.state.settings.default_profile_id == profile.as_str();
        let spaces = self.state.settings.spaces_enabled;
        let only = self.state.profile_order.len() <= 1
            || (spaces && !ardia_state::profile_circles::can_delete_space(&self.state, &profile));
        let items = vec![
            NativeMenuItem::new("rename", "Rename…", "pencil"),
            NativeMenuItem::new(
                "icon",
                if found.icon.is_some() {
                    "Change Icon…"
                } else {
                    "Add Icon…"
                },
                "photo",
            ),
            NativeMenuItem::new("color", "Color", "paintpalette").children(colors),
            NativeMenuItem::separator(),
        ];
        let mut items = items;
        if let Some(on) = shares_top_apps.filter(|_| !spaces) {
            items.push(
                NativeMenuItem::new("topApps", "Share Top Apps", "square.grid.2x2").checked(on),
            );
            items.push(NativeMenuItem::separator());
        }
        items.extend([
            NativeMenuItem::new(
                "details",
                if spaces {
                    "Show Space Details"
                } else {
                    "Show Profile Details"
                },
                "info.circle",
            ),
            NativeMenuItem::new(
                "default",
                if spaces {
                    "Make Default Space"
                } else {
                    "Make Default Profile"
                },
                "star",
            )
            .enabled(!is_default),
            NativeMenuItem::separator(),
            NativeMenuItem::new(
                "delete",
                if spaces {
                    "Delete Space…"
                } else {
                    "Delete Profile…"
                },
                "trash",
            )
            .enabled(!only),
        ]);
        let trigger = gpui::Bounds::new(window.mouse_position(), gpui::Size::default());
        let choice = fitted_menu::Popup::show(
            &self.popup,
            self.host.as_ref(),
            items,
            trigger,
            self.look.p,
            window,
            cx,
        );
        cx.spawn_in(window, async move |view, cx| {
            let Ok(Some(choice)) = choice.await else {
                return;
            };
            let _ = view.update_in(cx, |view, window, cx| {
                view.pick_profile_menu(profile, &choice, window, cx);
            });
        })
        .detach();
    }

    pub(super) fn pick_profile_menu(
        &mut self,
        profile: ardia_state::ProfileId,
        choice: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(key) = choice.strip_prefix("color:") {
            if let Some(color) = ardia_theme::ProfileColor::ALL
                .into_iter()
                .find(|c| c.key() == key)
            {
                self.host.dispatch(Action::UpdateProfile {
                    profile,
                    patch: ardia_state::ProfilePatch {
                        color: Some(color),
                        ..ardia_state::ProfilePatch::default()
                    },
                });
            }
            return;
        }
        match choice {
            "rename" => self.open_rename(profile, window, cx),
            "details" => {
                self.profile = Some(profile);
                cx.notify();
            }
            "icon" => {
                let anchor = profiles::anchor_of(&profiles::pill_anchor_key(profile.as_str()));
                for msg in profiles::icon_picker_msgs(&profile, anchor) {
                    self.handle(msg, window, cx);
                }
            }
            "topApps" => {
                let on = self
                    .state
                    .profile(profile.as_str())
                    .is_some_and(|found| found.share_top_apps());
                self.host.dispatch(Action::UpdateProfile {
                    profile,
                    patch: ardia_state::ProfilePatch {
                        share_top_apps: Some(!on),
                        ..ardia_state::ProfilePatch::default()
                    },
                });
            }
            "default" => self.host.dispatch(crate::settings::panes::update_settings(
                ardia_state::settings::SettingsPatch::new()
                    .set("defaultProfileId", profile.to_string()),
            )),
            "delete" => {
                self.profile = Some(profile);
                self.confirm_delete_profile(window, cx);
            }
            _ => {}
        }
    }
}
