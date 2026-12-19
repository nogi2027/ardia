use super::*;

impl Tx<'_> {
    pub(super) fn adopt_parked_pins(&mut self, window: &WindowId, profile: &ProfileId) -> u64 {
        if profile.is_incognito()
            || !self.s.profiles.contains_key(profile)
            || self
                .s
                .windows
                .get(window)
                .is_none_or(|w| w.kind != WindowKind::Main)
        {
            return 0;
        }
        let Some(parked) = self.s.persisted.parked_pins.get(profile).cloned() else {
            return 0;
        };
        Arc::make_mut(&mut self.s.persisted)
            .parked_pins
            .shift_remove(profile);
        self.out.changes.note(Topics::PINS, false);
        let held_groups: HashMap<String, GroupId> = self
            .s
            .groups
            .values()
            .filter(|g| g.pinned && g.window_id == *window && &g.profile_id == profile)
            .map(|g| (g.pin_key().to_owned(), g.id.clone()))
            .collect();
        let mut held_pins: HashMap<String, TabId> = self.s.windows[window]
            .tab_ids
            .iter()
            .filter_map(|id| self.s.tabs.get(id))
            .filter(|t| t.is_pinned() && &t.profile_id == profile)
            .map(|t| (t.pin_key().to_owned(), t.id.clone()))
            .collect();
        for g in self
            .s
            .groups
            .values()
            .filter(|g| g.pinned && g.window_id == *window && &g.profile_id == profile)
        {
            for tid in &g.tab_ids {
                if let Some(t) = self.s.tabs.get(tid) {
                    held_pins
                        .entry(t.pin_key().to_owned())
                        .or_insert_with(|| tid.clone());
                }
            }
        }
        let parked_group_ids: HashSet<&str> = parked.groups.iter().map(|g| g.id.as_str()).collect();
        let split_panes: HashSet<String> = parked
            .splits
            .iter()
            .flatten()
            .flat_map(|shape| {
                shape
                    .clone()
                    .into_view(SplitId::new(""), window.clone())
                    .tab_ids()
            })
            .map(|id| id.as_str().to_owned())
            .collect();
        let mut made: Vec<(Option<String>, TabId)> = Vec::new();
        let mut tab_of: HashMap<String, TabId> = HashMap::new();
        let mut first_new: Option<TabId> = None;
        let mut adopted = 0u64;
        let mut unmatched = if self.s.settings.spaces_enabled
            && self.s.profiles.get(profile).is_some_and(|p| {
                p.share_top_apps() || p.top_apps == crate::profiles::TopAppSharing::All
            }) {
            let exact: HashSet<_> = parked.tabs.iter().map(|tab| tab.id.as_str()).collect();
            held_pins
                .iter()
                .filter(|(key, _)| !exact.contains(key.as_str()))
                .filter_map(|(_, id)| self.s.tabs.get(id))
                .filter(|tab| {
                    crate::pin_share::is_top_app(tab)
                        && self.s.group_of(tab.id.as_str()).is_none()
                        && self.s.split_of(tab.id.as_str()).is_none()
                })
                .cloned()
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        for parked_tab in &parked.tabs {
            if let Some(held_id) = held_pins.get(&parked_tab.id) {
                if split_panes.contains(&parked_tab.id)
                    && self.s.split_of(held_id.as_str()).is_none()
                {
                    tab_of.insert(parked_tab.id.clone(), held_id.clone());
                }
                match &parked_tab.group_id {
                    Some(group_key) if parked_group_ids.contains(group_key.as_str()) => {
                        if let Some(tab) = self.tab_mut(held_id)
                            && tab.pin.is_some()
                        {
                            tab.pin = None;
                            self.out.changes.note(Topics::TABS, false);
                        }
                        made.push((Some(group_key.clone()), held_id.clone()));
                    }
                    None => {
                        let desired_pin = parked_tab.snapshot.pin.clone().unwrap_or(TabPin::TILE);
                        if let Some(tab) = self.tab_mut(held_id)
                            && tab.pin.is_none()
                        {
                            tab.pin = Some(desired_pin);
                            self.out.changes.note(Topics::TABS, false);
                        }
                        made.push((None, held_id.clone()));
                    }
                    Some(_) => {}
                }
                continue;
            }
            let saved = &parked_tab.snapshot;
            if parked_tab.group_id.is_none()
                && saved.pin != Some(TabPin::Row)
                && !split_panes.contains(&parked_tab.id)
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
                continue;
            }
            let resolved_group = parked_tab
                .group_id
                .as_deref()
                .filter(|gid| parked_group_ids.contains(*gid));
            let mut snapshot = parked_tab.snapshot.clone();
            if resolved_group.is_some() {
                snapshot.pin = None;
            } else if snapshot.pin.is_none() {
                snapshot.pin = Some(TabPin::TILE);
            }
            let id = self.ids.tab();
            let mut tab = Tab::new(id.clone(), window.clone(), profile.clone(), "", self.now);
            tab.apply_snapshot(snapshot, self.now);
            tab.profile_id = profile.clone();
            if tab.pin.is_some() && tab.pinned_url.is_none() {
                tab.pinned_url = Some(tab.url.clone()).filter(|u| !u.is_empty());
            }
            let wake = parked_tab
                .restore_from
                .as_deref()
                .filter(|key| !self.s.tabs.contains_key(*key))
                .map(|key| crate::model::restore_id(&TabId::new(key)));
            tab.page = TabPage {
                wake,
                ..TabPage::ASLEEP
            };
            tab.pin_key = Some(parked_tab.id.clone());
            tab.unseen = false;
            Arc::make_mut(&mut self.s.tabs).insert(id.clone(), Arc::new(tab));
            self.note_tab(&id, Topics::TABS, false);
            adopted += 1;
            first_new.get_or_insert_with(|| id.clone());
            tab_of.insert(parked_tab.id.clone(), id.clone());
            made.push((resolved_group.map(str::to_owned), id));
        }
        let parent_of: HashMap<&str, &str> = parked
            .groups
            .iter()
            .filter_map(|g| g.parent_id.as_deref().map(|p| (g.id.as_str(), p)))
            .collect();
        let within = |key: Option<&str>, target: &str| {
            let mut seen: HashSet<&str> = HashSet::new();
            let mut at = key;
            while let Some(k) = at.filter(|k| seen.insert(k)) {
                if k == target {
                    return true;
                }
                at = parent_of.get(k).copied();
            }
            false
        };
        if !made.is_empty() {
            let group_ids: Vec<(GroupId, String)> = self
                .s
                .groups
                .values()
                .filter(|g| g.pinned && g.window_id == *window && &g.profile_id == profile)
                .map(|g| (g.id.clone(), g.pin_key().to_owned()))
                .collect();
            for (gid, gkey) in group_ids {
                let stale: HashSet<&TabId> = made
                    .iter()
                    .filter(|(target, _)| !within(target.as_deref(), &gkey))
                    .map(|(_, tid)| tid)
                    .collect();
                if stale.is_empty() {
                    continue;
                }
                if let Some(group) = Arc::make_mut(&mut self.s.groups).get_mut(&gid)
                    && group.tab_ids.iter().any(|t| stale.contains(t))
                {
                    Arc::make_mut(group).tab_ids.retain(|t| !stale.contains(t));
                    self.out.changes.note(Topics::GROUPS, false);
                }
            }
        }
        let mut group_of: HashMap<&str, GroupId> = HashMap::new();
        for g in &parked.groups {
            let members: Vec<TabId> = made
                .iter()
                .filter(|(gid, _)| within(gid.as_deref(), &g.id))
                .map(|(_, t)| t.clone())
                .collect();
            if let Some(existing_id) = held_groups.get(&g.id) {
                group_of.insert(g.id.as_str(), existing_id.clone());
                if !members.is_empty()
                    && let Some(existing) = Arc::make_mut(&mut self.s.groups).get_mut(existing_id)
                {
                    let existing = Arc::make_mut(existing);
                    let mut merged = Vec::with_capacity(members.len() + existing.tab_ids.len());
                    for m in &members {
                        if !merged.contains(m) {
                            merged.push(m.clone());
                        }
                    }
                    for m in &existing.tab_ids {
                        let moved_elsewhere = made
                            .iter()
                            .any(|(gid, t)| t == m && !within(gid.as_deref(), &g.id));
                        if !moved_elsewhere && !merged.contains(m) {
                            merged.push(m.clone());
                        }
                    }
                    existing.tab_ids = merged;
                    self.out.changes.note(Topics::GROUPS, false);
                }
                continue;
            }
            if members.is_empty() {
                continue;
            }
            let id = self.ids.group();
            let mut group = TabGroup::new(
                id.clone(),
                window.clone(),
                profile.clone(),
                members,
                self.now,
            );
            group.name = g.name.clone();
            group.icon = g.icon.clone();
            group.color = g.color;
            group.collapsed = g.collapsed;
            group.pinned = true;
            group.pin_key = Some(g.id.clone());
            group_of.insert(g.id.as_str(), id.clone());
            Arc::make_mut(&mut self.s.groups).insert(id, Arc::new(group));
            self.out.changes.note(Topics::GROUPS, false);
        }
        for g in &parked.groups {
            let Some(id) = group_of.get(g.id.as_str()) else {
                continue;
            };
            let parent = g
                .parent_id
                .as_deref()
                .and_then(|p| group_of.get(p))
                .cloned();
            if self
                .s
                .groups
                .get(id)
                .is_some_and(|group| group.parent_id != parent)
                && let Some(group) = Arc::make_mut(&mut self.s.groups).get_mut(id)
            {
                Arc::make_mut(group).parent_id = parent;
                self.out.changes.note(Topics::GROUPS, false);
            }
        }
        let nested = groups::nest_groups(&self.s.groups);
        if nested != *self.s.groups {
            self.s.groups = Arc::new(nested);
            self.out.changes.note(Topics::GROUPS, false);
        }
        if !made.is_empty()
            && let Some(current) = self.s.windows.get(window).map(|w| w.tab_ids.clone())
        {
            let group_index = groups::group_index_arc(&self.s.groups);
            let existing_set: HashSet<&TabId> = current.iter().collect();
            let lane_key = |id: &TabId| {
                let rank = self
                    .s
                    .tabs
                    .get(id)
                    .map_or(2, |t| section_rank(t, &group_index.pinned));
                let group = group_index.innermost.get(id).cloned();
                (rank, group)
            };
            let mut placed: HashSet<TabId> = HashSet::with_capacity(made.len());
            let mut next = Vec::with_capacity(made.len() + current.len());
            for (_, id) in &made {
                if placed.contains(id) {
                    continue;
                }
                if let Some(split) = self
                    .s
                    .split_of(id.as_str())
                    .filter(|s| s.window_id == *window)
                {
                    let target = lane_key(id);
                    for pane in split.tab_ids() {
                        if (pane == *id
                            || (existing_set.contains(&pane) && lane_key(&pane) == target))
                            && placed.insert(pane.clone())
                        {
                            next.push(pane);
                        }
                    }
                } else if placed.insert(id.clone()) {
                    next.push(id.clone());
                }
            }
            for id in &current {
                if !placed.contains(id) {
                    next.push(id.clone());
                }
            }
            if let Some(w) = self.window_mut(window) {
                w.tab_ids = next;
                if let Some(first) = first_new {
                    w.active_tab_ids
                        .entry(profile.clone())
                        .or_insert_with(|| first);
                }
            }
        }
        self.settle_groups();
        self.reorder_window(window);
        for shape in parked.splits.clone().unwrap_or_default() {
            let view = shape.into_view(self.ids.split(), window.clone());
            let panes: Option<Vec<TabId>> = view
                .tab_ids()
                .iter()
                .map(|key| tab_of.get(key.as_str()).cloned())
                .collect();
            let Some(panes) = panes.filter(|p| {
                p.len() >= 2
                    && p.iter().collect::<HashSet<_>>().len() == p.len()
                    && p.iter().all(|t| self.s.split_of(t.as_str()).is_none())
            }) else {
                continue;
            };
            let view = view.with_pane_ids(&panes).normalized();
            self.splits_mut().insert(view.id.clone(), Arc::new(view));
        }
        self.reorder_window(window);
        adopted
    }
}
