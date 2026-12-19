use super::*;

pub(super) fn skip_mirrors(
    state: &BrowserState,
    profile: &ProfileId,
    tabs: &mut Vec<ParkedTab>,
    held: &HashMap<String, TabId>,
    splits: &HashSet<String>,
) {
    if !state.settings.spaces_enabled
        || state.profiles[profile].top_apps == crate::profiles::TopAppSharing::None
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
        if parked_tab.group_id.is_none()
            && saved.pin != Some(TabPin::Row)
            && !splits.contains(&parked_tab.id)
            && let Some(index) = unmatched.iter().position(|tab| {
                let home = saved
                    .pinned_url
                    .as_deref()
                    .filter(|url| !url.is_empty())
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
