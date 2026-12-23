use super::*;

pub(super) fn skip_mirrors(
    state: &BrowserState,
    profile: &ProfileId,
    tabs: &mut Vec<ParkedTab>,
    held: &HashMap<String, TabId>,
    splits: &HashSet<String>,
) {
    if !state.settings.spaces_enabled
        || (!state.profiles[profile].share_top_apps && !state.profiles[profile].global_top_apps())
    {
        return;
    }
    let exact: HashSet<_> = tabs.iter().map(|tab| tab.id.as_str()).collect();
    let mut unmatched = held
        .iter()
        .filter(|(key, _)| !exact.contains(key.as_str()))
        .filter_map(|(_, id)| state.tabs.get(id))
        .filter(|tab| {
            crate::pin_share::is_top_app(tab)
                && state.group_of(tab.id.as_str()).is_none()
                && state.split_of(tab.id.as_str()).is_none()
        })
        .collect::<Vec<_>>();
    tabs.retain(|parked_tab| {
        if held.contains_key(&parked_tab.id) || unmatched.is_empty() {
            return true;
        }
        let saved = &parked_tab.snapshot;
        if top_app_mirror::is_parked_tile(parked_tab)
            && !splits.contains(&parked_tab.id)
            && let Some(index) = unmatched.iter().position(|tab| {
                let home = saved
                    .pinned_url
                    .as_deref()
                    .filter(|url| !crate::tabs::is_blank_address(url))
                    .unwrap_or(&saved.url);
                pin_mirror::pin_home(tab) == home
                    && tab.container_id == saved.container_id
                    && tab.custom_title == saved.custom_title
                    && tab.custom_icon == saved.custom_icon
                    && tab.tile_letters == saved.tile_letters
                    && tab.reopen_at_pinned_url == saved.reopen_at_pinned_url
            })
        {
            unmatched.swap_remove(index);
            return false;
        }

        true
    });
}

impl Tx<'_> {
    pub(super) fn restore_window_pins(&mut self) {
        for id in self.s.window_order.clone().iter() {
            if let Some(w) = self.s.windows.get(id)
                && w.kind == WindowKind::Main
                && self.s.persisted.parked_pins.contains_key(&w.profile_id)
            {
                let profile = w.profile_id.clone();
                self.adopt_parked_pins(id, &profile);
            }
        }
    }
}
