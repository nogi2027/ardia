use super::*;

fn webui_key(doc: &str) -> Option<String> {
    matches!(
        doc.as_bytes().first(),
        Some(b'a' | b'A' | b'c' | b'C' | b'v' | b'V')
    )
    .then(|| crate::omnibox::url::app_url_origin(doc))
    .flatten()
    .map(|_| crate::omnibox::url::url_for_display(doc))
}

fn direct_history_match<'a>(
    history: &'a History,
    home: &str,
    doc: &str,
    webui: Option<&str>,
) -> Option<&'a crate::history::HistoryEntry> {
    if let Some(entry) = history.get(home) {
        return Some(entry);
    }
    if !crate::omnibox::suggest::route_of(home).is_empty()
        && let Some(entry) = history.get(doc)
    {
        return Some(entry);
    }
    if let Some(app_key) = webui {
        if let Some(entry) = history.get(app_key) {
            return Some(entry);
        }
        let engine = crate::omnibox::url::to_engine_url(doc);
        if engine != doc
            && let Some(entry) = history.get(&engine)
        {
            return Some(entry);
        }
        if let Some(rest) = app_key.strip_prefix("ardia://")
            && let Some(entry) = history.get(&format!("about:{rest}"))
        {
            return Some(entry);
        }
    }
    None
}

struct HistoryFallback<'a> {
    by_doc: HashMap<&'a str, (usize, &'a crate::history::HistoryEntry)>,
    by_webui: HashMap<String, (usize, &'a crate::history::HistoryEntry)>,
}

impl<'a> HistoryFallback<'a> {
    fn build(history: &'a History) -> Self {
        let mut by_doc: HashMap<&'a str, (usize, &'a crate::history::HistoryEntry)> =
            HashMap::new();
        let mut by_webui: HashMap<String, (usize, &'a crate::history::HistoryEntry)> =
            HashMap::new();
        for (index, entry) in history.entries().enumerate() {
            let bytes = entry.url.as_bytes();
            if bytes.contains(&b'#') && !crate::omnibox::suggest::route_of(&entry.url).is_empty() {
                let doc = crate::omnibox::suggest::document_key(&entry.url);
                by_doc.entry(doc).or_insert((index, entry));
            }
            if matches!(bytes.first(), Some(b'a' | b'A' | b'c' | b'C' | b'v' | b'V')) {
                let doc = crate::omnibox::suggest::document_key(&entry.url);
                if let Some(key) = webui_key(doc) {
                    by_webui.entry(key).or_insert((index, entry));
                }
            }
        }
        Self { by_doc, by_webui }
    }

    fn find(&self, doc: &str, webui: Option<&str>) -> Option<&'a crate::history::HistoryEntry> {
        let doc_hit = self.by_doc.get(doc).copied();
        let webui_hit = webui.and_then(|key| self.by_webui.get(key).copied());
        match (doc_hit, webui_hit) {
            (Some((a, ea)), Some((b, eb))) => Some(if a <= b { ea } else { eb }),
            (Some((_, e)), None) | (None, Some((_, e))) => Some(e),
            (None, None) => None,
        }
    }
}

pub(crate) struct HistoryPageLookup<'a> {
    history: &'a History,
    fallback: Option<HistoryFallback<'a>>,
}

impl<'a> HistoryPageLookup<'a> {
    pub(crate) fn new(history: &'a History) -> Self {
        Self {
            history,
            fallback: None,
        }
    }

    pub(crate) fn find(&mut self, home: &str) -> Option<&'a crate::history::HistoryEntry> {
        let doc = crate::omnibox::suggest::document_key(home);
        let webui = webui_key(doc);
        if let Some(entry) = direct_history_match(self.history, home, doc, webui.as_deref()) {
            return Some(entry);
        }
        let fallback = self
            .fallback
            .get_or_insert_with(|| HistoryFallback::build(self.history));
        fallback.find(doc, webui.as_deref())
    }
}

pub(crate) fn find_history_page<'a>(
    history: &'a History,
    home: &str,
) -> Option<&'a crate::history::HistoryEntry> {
    let doc = crate::omnibox::suggest::document_key(home);
    let webui = webui_key(doc);
    if let Some(entry) = direct_history_match(history, home, doc, webui.as_deref()) {
        return Some(entry);
    }
    if webui.is_some() {
        return history
            .entries()
            .find(|e| crate::tabs::same_page_key(&e.url, home));
    }
    let prefix = doc.as_bytes();
    let min_len = prefix.len().saturating_add(2);
    history.entries().find(|e| {
        let bytes = e.url.as_bytes();
        bytes.len() >= min_len
            && matches!(
                bytes.get(prefix.len()..),
                Some(
                    [b'#', b'/', ..]
                        | [b'#', b'!', b'/', ..]
                        | [b'/', b'#', b'/', ..]
                        | [b'/', b'#', b'!', b'/', ..]
                )
            )
            && &bytes[..prefix.len()] == prefix
    })
}

pub(crate) fn parked_tab_snapshot_with(
    settings: &crate::settings::Settings,
    mut history: Option<&mut HistoryPageLookup<'_>>,
    tab: &Tab,
    group_id: Option<String>,
    include_restore_from: bool,
) -> ParkedTab {
    let mut snapshot = tab.snapshot();
    let home = tab.pinned_url.as_deref().filter(|_| {
        pin_homes::away_from_home(tab) && pin_homes::reopens_at_pinned_url(settings, tab)
    });
    if let Some(home) = home {
        let seen = history.as_mut().and_then(|lookup| lookup.find(home));
        snapshot.url = home.to_owned();
        if let Some(seen) = seen {
            snapshot.title = seen.title.clone();
            snapshot.favicon = seen.favicon.clone().or(snapshot.favicon);
        }
    }
    ParkedTab {
        snapshot,
        id: tab.pin_key().to_owned(),
        group_id,
        restore_from: (include_restore_from && home.is_none() && !tab.url.is_empty())
            .then(|| tab.history_key().to_string())
            .filter(|_| !tab.profile_id.is_incognito()),
    }
}

impl Tx<'_> {
    pub(super) fn set_window_frame(
        &mut self,
        window: &WindowId,
        frame: Option<Frame>,
        maximized: bool,
        fitted: bool,
    ) -> Result<(), ActionError> {
        let frame = frame.filter(Frame::is_valid);
        let current = self.require_window(window)?;
        let resized = match (current.frame, frame) {
            (Some(was), Some(now)) => was.width != now.width || was.height != now.height,
            (None, Some(_)) => true,
            (_, None) => false,
        };
        let little = current.kind == WindowKind::LittleArdia;
        self.edit_window(window, Topics::WINDOWS, |w| {
            if maximized && !w.maximized {
                w.restored_frame = w.frame;
            }
            w.frame = frame;
            w.maximized = maximized;
        })?;
        if let Some(frame) = frame.filter(|_| little && resized && !fitted) {
            self.remember_little_ardia_size(frame);
        }
        Ok(())
    }

    fn remember_little_ardia_size(&mut self, frame: Frame) {
        let size = [frame.width.round(), frame.height.round()];
        if self.s.settings.little_ardia_size == size {
            return;
        }
        Arc::make_mut(&mut self.s.settings).little_ardia_size = size;
        self.out.changes.note(Topics::SETTINGS, false);
    }

    pub(super) fn closed_window_entry(
        &self,
        w: &BrowserWindow,
        keeps_last: bool,
    ) -> Option<ClosedWindow> {
        let group_index = groups::group_index_arc(&self.s.groups);
        let shares = crate::tab_share::shares_tabs(self.s) && w.kind == WindowKind::Main;
        let other_shared: HashSet<(&ProfileId, &str)> = if shares {
            self.s
                .tabs
                .values()
                .filter(|x| {
                    x.window_id != w.id
                        && self
                            .s
                            .windows
                            .get(&x.window_id)
                            .is_some_and(|other| other.kind == WindowKind::Main)
                })
                .map(|x| (&x.profile_id, x.pin_key()))
                .collect()
        } else {
            HashSet::new()
        };
        let regular: Vec<Arc<Tab>> = w
            .tab_ids
            .iter()
            .filter_map(|t| self.s.tabs.get(t))
            .filter(|t| !t.is_pinned() && !group_index.pinned.contains(&t.id))
            .filter(|t| {
                if t.window_id != w.id {
                    !crate::tab_share::shared_elsewhere(self.s, t)
                } else {
                    !(shares
                        && !other_shared.is_empty()
                        && !t.url.is_empty()
                        && t.live_item.is_none()
                        && !t.live.peek
                        && other_shared.contains(&(&t.profile_id, t.pin_key())))
                }
            })
            .cloned()
            .collect();
        let keeps = keeps_last
            && w.tab_ids
                .iter()
                .any(|t| self.s.tabs.get(t).is_some_and(|t| !t.url.is_empty()));
        if !keeps && regular.iter().all(|t| t.url.is_empty()) {
            return None;
        }
        let active: HashSet<&TabId> = w.active_tab_ids.values().collect();
        let regular_index: HashMap<&TabId, usize> = regular
            .iter()
            .enumerate()
            .map(|(i, t)| (&t.id, i))
            .collect();
        let index_of = |id: &TabId| regular_index.get(id).copied();
        let groups: Vec<_> = self
            .s
            .groups
            .values()
            .filter(|g| g.window_id == w.id && !g.pinned)
            .map(|g| ClosedWindowGroup {
                id: g.id.clone(),
                name: g.name.clone(),
                icon: g.icon.clone(),
                color: g.color,
                collapsed: g.collapsed,
                pinned: false,
                created_at: g.created_at,
                parent_id: g.parent_id.clone(),
                tab_indexes: g.tab_ids.iter().filter_map(index_of).collect(),
                extra: Default::default(),
            })
            .collect();
        let splits: Vec<SplitShape> = self
            .s
            .splits
            .values()
            .filter(|s| s.window_id == w.id)
            .filter_map(|s| {
                let at: Option<Vec<TabId>> = s
                    .tab_ids()
                    .iter()
                    .map(|t| index_of(t).map(|i| TabId::new(i.to_string())))
                    .collect();
                at.map(|at| SplitShape::of(&s.with_pane_ids(&at)))
            })
            .collect();
        let shown = w.active_tab().and_then(|t| self.s.tabs.get(t));
        let active_pin = shown
            .filter(|t| keeps && self.s.in_pinned_container(t.id.as_str()))
            .map(|t| t.pin_key().to_owned());
        Some(ClosedWindow {
            kind: crate::closed::ClosedKind::Window,
            id: self.ids.entry("cw"),
            window: ClosedWindowFrame {
                profile_id: Some(w.profile_id.clone()),
                frame: w.frame,
                restored_frame: w.restored_frame,
                maximized: w.maximized,
                tab_layout: w.tab_layout,
                auto_hide_tabs: w.auto_hide_tabs,
                profiles_left_at: w.profiles_left_at.clone(),
                emptied_profiles: w.emptied_profiles.clone(),
                extra: Default::default(),
            },
            tabs: regular
                .iter()
                .map(|t| ClosedWindowTab {
                    snapshot: t.snapshot(),
                    active: active.contains(&t.id),
                    tab_id: Some(t.history_key()),
                })
                .collect(),
            extra: TabGroup::closed_chromium_ids(&self.s.groups, groups.iter().map(|g| &g.id)),
            groups,
            splits: (!splits.is_empty()).then_some(splits),
            closed_at: self.now,
            last_window: keeps,
            active_pin,
        })
    }

    pub(crate) fn close_window(&mut self, window: &WindowId, keeps_last: bool) -> usize {
        let mut handed_over = 0;
        let mut pins_heir: Option<PinsHeir> = None;
        if self.s.windows.contains_key(window) {
            let back = crate::pin_share::return_shared_pages(self.s, window);
            self.out.changes.note_settled(self.s, &back);
            *self.s = back;
            pins_heir = self.pins_heir(window);
            handed_over = self.hand_over_tabs(window);
        }
        let Some(w) = self.s.windows.get(window).cloned() else {
            return handed_over;
        };
        let focused = self.s.focus_order.first() == Some(window);
        match w.kind {
            WindowKind::Main => {
                let last = self.is_last_main_window(window);
                let entry = self.closed_window_entry(&w, last && keeps_last);
                if last && self.s.closed.windows.iter().any(|c| c.last_window) {
                    self.closed_mut().drop_last_window_marks();
                }
                if let Some(entry) = entry {
                    self.closed_mut().push_window(entry);
                }
                if last {
                    self.remember_last_window_placement(&w);
                }
                self.park_pins(&w);
            }
            WindowKind::LittleArdia => {
                let tabs = w.tab_ids.clone();
                self.remove_tabs(&tabs, true);
            }
            WindowKind::Incognito if self.s.closed.tabs.iter().any(|c| c.window_id == *window) => {
                self.closed_mut().tabs.retain(|c| c.window_id != *window);
            }
            _ => {}
        }
        let mut all: Vec<TabId> = w.tab_ids.clone();
        all.extend(w.chrome.peek.as_ref().map(|p| p.tab_id.clone()));
        if all.len() > 8 {
            let gone: HashSet<&TabId> = all.iter().collect();
            Arc::make_mut(&mut self.s.tabs).retain(|id, _| !gone.contains(id));
        } else {
            let tabs = Arc::make_mut(&mut self.s.tabs);
            for id in &all {
                tabs.shift_remove(id);
            }
        }
        for id in &all {
            self.note_tab(id, Topics::TABS, false);
        }
        if self.s.groups.values().any(|g| g.window_id == *window) {
            let groups: groups::Groups = self
                .s
                .groups
                .iter()
                .filter(|(_, g)| g.window_id != *window)
                .map(|(k, g)| (k.clone(), Arc::clone(g)))
                .collect();
            self.set_groups(groups);
        }
        if self.s.splits.values().any(|s| s.window_id == *window) {
            self.splits_mut().retain(|_, s| s.window_id != *window);
        }
        Arc::make_mut(&mut self.s.windows).shift_remove(window);
        Arc::make_mut(&mut self.s.window_order).retain(|w| w != window);
        Arc::make_mut(&mut self.s.focus_order).retain(|w| w != window);
        if self.s.cleared.contains_key(window) {
            Arc::make_mut(&mut self.s.cleared).shift_remove(window);
        }
        if focused && w.kind != WindowKind::Incognito {
            let next = self
                .s
                .focus_order
                .iter()
                .filter_map(|f| self.s.windows.get(f))
                .find(|o| o.kind != WindowKind::LittleArdia)
                .map(|o| o.profile_id.clone());
            if let Some(profile) = next
                .map(|p| {
                    if p.is_incognito() {
                        p.incognito_original()
                    } else {
                        p
                    }
                })
                .filter(|p| self.s.profiles.contains_key(p))
            {
                self.s.last_profile_id = Some(profile);
            }
        }
        if w.kind == WindowKind::Incognito {
            self.end_private_downloads(&w.profile_id);
        }
        self.note_window(window, Topics::WINDOWS | Topics::FOCUS);
        self.out.closed_windows.push(window.clone());
        if let Some(heir) = pins_heir {
            self.hand_over_pins(heir);
        }
        handed_over
    }

    fn pins_heir(&self, window: &WindowId) -> Option<PinsHeir> {
        let heir = crate::tab_share::heir_window(self.s, window)?;
        let mut profiles: Vec<ProfileId> = Vec::new();
        for id in crate::tab_share::tabs_handed_over(self.s, window) {
            if let Some(t) = self.s.tabs.get(&id)
                && !profiles.contains(&t.profile_id)
            {
                profiles.push(t.profile_id.clone());
            }
        }
        if profiles.is_empty() {
            return None;
        }
        let held_by: HashMap<TabId, ProfileId> = self
            .s
            .tabs
            .values()
            .map(|t| (t.id.clone(), t.profile_id.clone()))
            .collect();
        Some(PinsHeir {
            window: heir,
            profiles,
            held_by,
        })
    }

    fn hand_over_pins(&mut self, heir: PinsHeir) {
        if !self.s.windows.contains_key(&heir.window) {
            return;
        }
        let mut kept = 0u64;
        let mut renewed = 0u64;
        for profile in &heir.profiles {
            let Some(park) = self.s.persisted.parked_pins.get(profile).cloned() else {
                continue;
            };
            let before: HashSet<TabId> = self.s.tabs.keys().cloned().collect();
            self.adopt_parked_pins(&heir.window, profile);
            kept += park.tabs.len() as u64;
            renewed += self
                .s
                .tabs
                .values()
                .filter(|t| !before.contains(&t.id) && t.profile_id == *profile)
                .filter_map(|t| t.pin_key.as_ref())
                .map(|key| TabId::new(key.as_str()))
                .filter(|key| !self.s.tabs.contains_key(key))
                .filter(|key| heir.held_by.get(key).is_some_and(|p| p != profile))
                .count() as u64;
        }
        if kept > 0 {
            self.out.counts.push(("window_close_pins_kept", kept));
            self.out
                .counts
                .push(("window_close_pin_ids_renewed", renewed));
        }
    }

    pub(super) fn open_last_window_or_new(&mut self) -> Result<WindowId, ActionError> {
        if let Some(open) = self.s.main_window_for(None).cloned() {
            self.focus_window(&open)?;
            self.out.window = Some(open.clone());
            return Ok(open);
        }
        match self
            .s
            .closed
            .windows
            .last()
            .filter(|c| c.last_window)
            .cloned()
        {
            Some(entry) => self.restore_window(&entry, WindowRestore::Session),
            None => self.open_window(WindowKind::Main, None, None, None),
        }
    }

    pub(super) fn park_pins(&mut self, w: &BrowserWindow) {
        self.park_window_pins(w, true);
    }

    pub(crate) fn park_pins_for_launch(&mut self, w: &BrowserWindow) {
        self.park_window_pins(w, false);
    }

    fn park_window_pins(&mut self, w: &BrowserWindow, skip_if_others_hold: bool) {
        let others_hold: HashSet<ProfileId> = if skip_if_others_hold {
            self.s
                .windows
                .values()
                .filter(|o| o.id != w.id && o.kind == WindowKind::Main)
                .flat_map(|o| {
                    o.tab_ids
                        .iter()
                        .filter(|t| self.s.in_pinned_container(t.as_str()))
                        .filter_map(|t| self.s.tabs.get(t))
                        .map(|t| t.profile_id.clone())
                })
                .collect()
        } else {
            HashSet::new()
        };
        let mut parked: Vec<(ProfileId, ParkedPins)> = Vec::new();
        for profile in w
            .tab_ids
            .iter()
            .filter(|t| self.s.in_pinned_container(t.as_str()))
            .filter_map(|t| self.s.tabs.get(t))
            .map(|t| t.profile_id.clone())
        {
            if others_hold.contains(&profile)
                || profile.is_incognito()
                || parked.iter().any(|(p, _)| *p == profile)
            {
                continue;
            }
            let pinned_groups: Vec<&Arc<TabGroup>> = self
                .s
                .groups
                .values()
                .filter(|g| g.window_id == w.id && g.pinned && g.profile_id == profile)
                .collect();
            let innermost = |t: &Tab| {
                pinned_groups
                    .iter()
                    .filter(|g| g.tab_ids.contains(&t.id))
                    .max_by_key(|g| groups::depth(&self.s.groups, g.id.as_str()))
            };
            let mut history_lookup = self
                .s
                .history_of(&profile)
                .map(|h| HistoryPageLookup::new(h));
            let own: Vec<&Arc<Tab>> = w
                .tab_ids
                .iter()
                .filter_map(|t| self.s.tabs.get(t))
                .filter(|t| t.profile_id == profile)
                .filter(|t| t.is_pinned() || innermost(t).is_some())
                .collect();
            let tabs: Vec<ParkedTab> = own
                .iter()
                .map(|t| {
                    let group_id = if t.is_pinned() {
                        None
                    } else {
                        innermost(t).map(|g| g.pin_key().to_owned())
                    };
                    parked_tab_snapshot_with(
                        &self.s.settings,
                        history_lookup.as_mut(),
                        t,
                        group_id,
                        true,
                    )
                })
                .collect();
            let pane_keys: HashMap<&TabId, &str> = own
                .iter()
                .filter(|t| t.pin.as_ref().is_none_or(TabPin::is_row))
                .map(|t| (&t.id, t.pin_key()))
                .collect();
            let splits: Vec<SplitShape> = self
                .s
                .splits
                .values()
                .filter(|v| v.window_id == w.id)
                .filter_map(|v| {
                    let keys: Option<Vec<TabId>> = v
                        .tab_ids()
                        .iter()
                        .map(|t| pane_keys.get(t).map(|k| TabId::new(*k)))
                        .collect();
                    keys.map(|keys| SplitShape::of(&v.with_pane_ids(&keys)))
                })
                .collect();
            let groups = pinned_groups
                .iter()
                .map(|g| ParkedGroup {
                    id: g.pin_key().to_owned(),
                    name: g.name.clone(),
                    icon: g.icon.clone(),
                    color: g.color,
                    collapsed: g.collapsed,
                    parent_id: g
                        .parent_id
                        .as_ref()
                        .and_then(|p| pinned_groups.iter().find(|x| x.id == *p))
                        .map(|p| p.pin_key().to_owned()),
                })
                .collect();
            parked.push((
                profile,
                ParkedPins {
                    tabs,
                    groups,
                    splits: (!splits.is_empty()).then_some(splits),
                },
            ));
        }
        if parked.is_empty() {
            return;
        }
        let persisted = Arc::make_mut(&mut self.s.persisted);
        for (profile, mut pins) in parked {
            if let Some(existing) = persisted.parked_pins.get(&profile) {
                let tab_ids: HashSet<String> = pins.tabs.iter().map(|t| t.id.clone()).collect();
                for t in &existing.tabs {
                    if !tab_ids.contains(&t.id) {
                        pins.tabs.push(t.clone());
                    }
                }
                let group_ids: HashSet<String> = pins.groups.iter().map(|g| g.id.clone()).collect();
                for g in &existing.groups {
                    if !group_ids.contains(&g.id) {
                        pins.groups.push(g.clone());
                    }
                }
                if let Some(old_splits) = &existing.splits {
                    let current_split_panes: HashSet<String> = pins
                        .splits
                        .iter()
                        .flatten()
                        .flat_map(|s| s.slots.iter().flat_map(|slot| slot.tab_ids()))
                        .map(|id| id.as_str().to_owned())
                        .collect();
                    let out = pins.splits.get_or_insert_with(Vec::new);
                    for s in old_splits {
                        let panes: Vec<String> = s
                            .slots
                            .iter()
                            .flat_map(|slot| slot.tab_ids())
                            .map(|id| id.as_str().to_owned())
                            .collect();
                        let all_in_current = panes.iter().all(|p| tab_ids.contains(p));
                        let conflicts = panes.iter().any(|p| current_split_panes.contains(p));
                        if !all_in_current && !conflicts && !out.contains(s) {
                            out.push(s.clone());
                        }
                    }
                    if out.is_empty() {
                        pins.splits = None;
                    }
                }
            }
            persisted.parked_pins.insert(profile, pins);
        }
        self.out.changes.note(Topics::PINS, false);
    }

    pub(super) fn open_window_with_focus(
        &mut self,
        kind: WindowKind,
        profile: Option<ProfileId>,
        url: Option<String>,
        frame: Option<Frame>,
        focus: bool,
    ) -> Result<WindowId, ActionError> {
        let blank_little =
            kind == WindowKind::LittleArdia && url.as_deref().is_none_or(str::is_empty);
        let (id, profile_id) = self.open_bare_window(kind, profile, frame, focus);
        if kind.has_tabs() {
            let tab = self.new_tab(
                &id,
                NewTab {
                    url,
                    profile: Some(profile_id),
                    ..NewTab::default()
                },
            )?;
            self.activate(&tab);
        }
        if blank_little {
            self.edit_window(&id, Topics::WINDOWS, |w| {
                w.chrome.command_bar = CommandBarState {
                    open: true,
                    initial_text: String::new(),
                    new_tab: None,
                    placement: crate::windows::CommandBarPlacementState::Field,
                };
            })?;
        }
        self.out.window = Some(id.clone());
        Ok(id)
    }

    pub(super) fn open_torn_off_window(
        &mut self,
        tabs: &[TabId],
        frame: Option<Frame>,
    ) -> Result<(WindowId, Vec<TabId>), ActionError> {
        let first = self.require_listed_tab(
            tabs.first()
                .ok_or(ActionError::Invalid("no tabs to tear off"))?,
        )?;
        let source = self.require_window(&first.window_id)?;
        if source.kind != WindowKind::Main || first.profile_id.is_incognito() {
            return Err(ActionError::Invalid(
                "only a regular window's tabs tear off into a new window",
            ));
        }
        for id in tabs {
            if self.require_listed_tab(id)?.window_id != source.id {
                return Err(ActionError::Invalid(
                    "tabs only tear off together from one window",
                ));
            }
        }
        let id = self.open_window(
            WindowKind::Main,
            Some(first.profile_id.clone()),
            None,
            frame,
        )?;
        if let Some(on) = source.auto_hide_tabs {
            if let Some(w) = self.window_mut(&id) {
                w.auto_hide_tabs = Some(on);
            }
            self.out.counts.push(("torn_off_windows_kept_auto_hide", 1));
        }
        let blank: Vec<TabId> = self.s.windows[&id]
            .tab_ids
            .iter()
            .filter(|t| {
                self.s
                    .tabs
                    .get(*t)
                    .is_some_and(|t| t.url.is_empty() && !t.is_pinned())
            })
            .cloned()
            .collect();
        self.out.window = Some(id.clone());
        Ok((id, blank))
    }

    pub(super) fn move_torn_off(
        &mut self,
        tabs: &[TabId],
        window: &WindowId,
        blank: &[TabId],
    ) -> Result<(), ActionError> {
        let carried = self.groups_held_by(tabs);
        let mut shown: Vec<TabId> = Vec::new();
        for tab in tabs {
            let t = self.require_listed_tab(tab)?;
            let mirrored = (crate::tab_share::shares_tabs(self.s)
                || self.s.in_pinned_container(tab.as_str()))
            .then(|| self.mirrored_copy(window, &t))
            .flatten();
            match mirrored {
                Some(copy) => shown.push(copy),
                None => {
                    self.move_tab(tab, window, usize::MAX)?;
                    shown.push(tab.clone());
                }
            }
        }
        self.land_carried_groups(window, &carried);
        if let Some(first) = shown.first() {
            self.activate(first);
        }
        let blank: Vec<TabId> = blank
            .iter()
            .filter(|t| !tabs.contains(t) && self.s.tabs.contains_key(*t))
            .cloned()
            .collect();
        if !blank.is_empty() {
            self.close_tabs(&blank, false);
        }
        self.out.window = Some(window.clone());
        Ok(())
    }

    pub(super) fn mirrored_copy(&self, window: &WindowId, tab: &Tab) -> Option<TabId> {
        self.s
            .windows
            .get(window)?
            .tab_ids
            .iter()
            .find(|id| {
                **id != tab.id
                    && self.s.tabs.get(*id).is_some_and(|c| {
                        c.profile_id == tab.profile_id && c.pin_key() == tab.pin_key()
                    })
            })
            .cloned()
    }

    pub(super) fn open_bare_window(
        &mut self,
        kind: WindowKind,
        profile: Option<ProfileId>,
        frame: Option<Frame>,
        focus: bool,
    ) -> (WindowId, ProfileId) {
        let id = self.ids.window();
        let focused = (kind != WindowKind::LittleArdia)
            .then(|| self.s.focus_order.first())
            .flatten()
            .and_then(|f| self.s.windows.get(f))
            .map(|w| {
                if w.profile_id.is_incognito() {
                    w.profile_id.incognito_original()
                } else {
                    w.profile_id.clone()
                }
            });
        let base = profile
            .or(focused)
            .filter(|p| self.s.profiles.contains_key(p))
            .unwrap_or_else(|| self.s.last_active_profile());
        if focus && kind != WindowKind::LittleArdia {
            self.s.last_profile_id = Some(base.clone());
        }
        let profile_id = if kind == WindowKind::Incognito {
            ProfileId::incognito(&id, &base)
        } else {
            base
        };
        let mut w = BrowserWindow::new(id.clone(), kind, profile_id.clone(), self.now);
        w.frame = frame;
        Arc::make_mut(&mut self.s.windows).insert(id.clone(), Arc::new(w));
        Arc::make_mut(&mut self.s.window_order).push(id.clone());
        if focus {
            Arc::make_mut(&mut self.s.focus_order).insert(0, id.clone());
            self.out.changes.note(Topics::FOCUS, false);
        }
        self.note_window(&id, Topics::WINDOWS);
        if kind == WindowKind::Main {
            self.adopt_parked_pins(&id, &profile_id);
        }
        (id, profile_id)
    }

    pub(super) fn focus_window(&mut self, window: &WindowId) -> Result<(), ActionError> {
        let w = self.require_window(window)?;
        let order = Arc::make_mut(&mut self.s.focus_order);
        order.retain(|id| id != window);
        order.insert(0, window.clone());
        if w.kind == WindowKind::Main && !w.profile_id.is_incognito() {
            self.s.last_profile_id = Some(w.profile_id.clone());
        }
        self.note_window(window, Topics::FOCUS);
        Ok(())
    }

    pub(super) fn switch_profile(
        &mut self,
        window: &WindowId,
        profile: &ProfileId,
    ) -> Result<(), ActionError> {
        let w = self.require_window(window)?;
        if !self.s.profiles.contains_key(profile) {
            return Err(ActionError::NoProfile(profile.to_string()));
        }
        if w.kind == WindowKind::Incognito {
            return Err(ActionError::Invalid("incognito windows keep their profile"));
        }
        if w.kind == WindowKind::LittleArdia {
            return self.reopen_little_in_profile(window, profile);
        }
        if &w.profile_id != profile {
            self.leave_profile_chrome(window, profile);
        }
        if !w.kind.has_tabs() {
            if let Some(w) = self.window_mut(window) {
                w.profile_id = profile.clone();
            }
            return Ok(());
        }
        if w.kind == WindowKind::Main {
            let adopted = self.adopt_parked_pins(window, profile);
            if adopted > 0 {
                self.out
                    .counts
                    .push(("profile_switch_parked_pins_adopted", adopted));
            }
        }
        let remembered = w
            .active_tab_ids
            .get(profile)
            .filter(|t| self.s.tabs.get(*t).is_some_and(|t| t.window_id == *window))
            .cloned();
        let awake = || {
            self.s.windows[window]
                .tab_ids
                .iter()
                .find(|t| {
                    self.s
                        .tabs
                        .get(*t)
                        .is_some_and(|t| &t.profile_id == profile && !t.page.is_asleep())
                })
                .cloned()
        };
        let active = match remembered.or_else(awake) {
            Some(active) => active,
            None => self.new_tab(
                window,
                NewTab {
                    profile: Some(profile.clone()),
                    background: true,
                    ..NewTab::default()
                },
            )?,
        };
        let swapped = crate::pin_share::holder_of(self.s, &active)
            .filter(|h| h.window_id == *window)
            .and_then(|_| crate::pin_share::swap_pin_page(self.s, &active));
        let active = match swapped {
            Some(swapped) => {
                self.out.changes.note_settled(self.s, &swapped.state);
                *self.s = swapped.state;
                swapped.holder
            }
            None => active,
        };
        if let Some(w) = self.window_mut(window) {
            w.profile_id = profile.clone();
        }
        self.activate_in_place(&active);
        if w.kind == WindowKind::Main && self.s.focus_order.first() == Some(window) {
            self.s.last_profile_id = Some(profile.clone());
            self.out.changes.note(Topics::FOCUS, false);
        }
        Ok(())
    }

    fn reopen_little_in_profile(
        &mut self,
        window: &WindowId,
        profile: &ProfileId,
    ) -> Result<(), ActionError> {
        let w = self.require_window(window)?;
        if &w.profile_id == profile {
            return Ok(());
        }
        let shown = self.s.active_tab(window.as_str()).cloned();
        let page = self.new_tab(
            window,
            NewTab {
                profile: Some(profile.clone()),
                ..NewTab::default()
            },
        )?;
        if let Some(shown) = shown.as_ref().filter(|t| !t.url.is_empty())
            && let Some(t) = self.tab_mut(&page)
        {
            t.url = shown.url.clone();
            t.title = shown.title.clone();
            t.favicon = shown.favicon.clone();
            t.page = TabPage::loaded_at(&t.url);
        }
        let shown = shown.map(|t| t.id.clone());
        let hidden: Vec<TabId> = w
            .tab_ids
            .iter()
            .filter(|t| **t != page && Some(*t) != shown.as_ref())
            .cloned()
            .collect();
        self.remove_tabs(&hidden, true);
        self.remove_tabs(&Vec::from_iter(shown), false);
        Ok(())
    }

    pub(super) fn leave_profile_chrome(&mut self, window: &WindowId, profile: &ProfileId) {
        let peek = self.s.windows[window]
            .chrome
            .peek
            .as_ref()
            .map(|p| p.tab_id.clone());
        let peek_elsewhere = peek.is_some_and(|peek| {
            self.s
                .tabs
                .get(&peek)
                .is_none_or(|t| &t.profile_id != profile)
        });
        if peek_elsewhere {
            let _ = self.close_peek(window);
        }
        let chrome = &self.s.windows[window].chrome;
        if chrome.selection.is_empty()
            && chrome.selection_anchor.is_none()
            && chrome.popover.is_none()
        {
            return;
        }
        if let Some(w) = self.window_mut_as(window, Topics::CHROME) {
            w.chrome.selection.clear();
            w.chrome.selection_anchor = None;
            w.chrome.popover = None;
        }
    }

    pub(super) fn promote_little(&mut self, window: &WindowId) -> Result<(), ActionError> {
        let w = self.require_window(window)?;
        if w.kind != WindowKind::LittleArdia {
            return Err(ActionError::Invalid(
                "only Little Ardia windows open in Ardia",
            ));
        }
        let tab = w
            .active_tab()
            .filter(|t| w.tab_ids.contains(t))
            .or_else(|| w.tab_ids.first())
            .cloned()
            .ok_or(ActionError::Invalid("Little Ardia has no page"))?;
        let profile = self.s.tabs.get(&tab).map(|t| t.profile_id.clone());
        let target = match self.s.main_window_for(profile.as_ref()).cloned() {
            Some(target) => target,
            None => {
                let created = self.open_window(WindowKind::Main, profile, None, None)?;
                let blank: Vec<TabId> = self.s.windows[&created]
                    .tab_ids
                    .iter()
                    .filter(|t| {
                        self.s
                            .tabs
                            .get(*t)
                            .is_some_and(|t| t.url.is_empty() && !t.is_pinned())
                    })
                    .cloned()
                    .collect();
                self.remove_tabs(&blank, false);
                created
            }
        };
        let index = {
            let tw = self.require_window(&target)?;
            let t = self.require_tab(&tab)?;
            self.insertion_index(&tw, &t, false)
        };
        self.move_tab(&tab, &target, index)?;
        if self.s.windows.contains_key(window) {
            self.close_window(window, false);
        }
        self.focus_window(&target)?;
        self.out.tab = Some(tab);
        self.out.window = Some(target);
        Ok(())
    }

    pub(super) fn push_toast(&mut self, window: WindowId, toast: Toast) -> Result<(), ActionError> {
        let w = self
            .window_mut_as(&window, Topics::CHROME)
            .ok_or_else(|| ActionError::NoWindow(window.to_string()))?;
        w.push_toast(toast);
        Ok(())
    }

    pub(super) fn dismiss_toast(&mut self, window: WindowId, id: u64) -> Result<(), ActionError> {
        let w = self
            .window_mut_as(&window, Topics::CHROME)
            .ok_or_else(|| ActionError::NoWindow(window.to_string()))?;
        w.chrome.toasts.retain(|t| t.id != id);
        Ok(())
    }
}

pub(super) struct PinsHeir {
    window: WindowId,
    profiles: Vec<ProfileId>,
    held_by: HashMap<TabId, ProfileId>,
}
