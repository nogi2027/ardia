use super::*;
use crate::profile_circles::{Destination, data_of, sharing_profiles};

impl Tx<'_> {
    pub(super) fn update_local_profile_names(&mut self) {
        if !self.s.settings.spaces_enabled {
            return;
        }
        let mut names = self.s.settings.local_profile_names.clone();
        let owners: std::collections::BTreeSet<_> = self
            .s
            .profiles
            .values()
            .map(|p| p.data_id.as_deref().unwrap_or(p.id.as_str()))
            .collect();
        names.retain(|id, _| owners.contains(id.as_str()));
        let mut next = 1;
        for id in self.s.profile_order.iter() {
            let Some(owner) = crate::profile_circles::data_of(self.s, id) else {
                continue;
            };
            if names.contains_key(&owner) {
                continue;
            }
            loop {
                let name = format!("Unnamed Profile {next}");
                next += 1;
                if !names.values().any(|n| n == &name) {
                    names.insert(owner, name);
                    break;
                }
            }
        }
        if self
            .s
            .settings
            .local_profile_icons
            .keys()
            .any(|id| !owners.contains(id.as_str()))
        {
            Arc::make_mut(&mut self.s.settings)
                .local_profile_icons
                .retain(|id, _| owners.contains(id.as_str()));
            self.out.changes.note(Topics::SETTINGS, false);
        }
        if names != self.s.settings.local_profile_names {
            Arc::make_mut(&mut self.s.settings).local_profile_names = names;
            self.out.changes.note(Topics::SETTINGS, false);
        }
    }

    pub(super) fn prepare_spaces(&mut self) {
        if self.s.settings.spaces_enabled {
            self.join_container_lists();
            self.update_local_profile_names();
        }
    }

    pub(super) fn move_space(
        &mut self,
        id: &ProfileId,
        target: Destination,
    ) -> Result<(), ActionError> {
        if !self.s.settings.spaces_enabled || !self.s.profiles.contains_key(id) {
            return Err(ActionError::Invalid("Space is unavailable"));
        }
        let with = match target {
            Destination::Existing(with) => with,
            Destination::New(name) => {
                let new = self.create_profile("New Space", None, None, None)?;
                Arc::make_mut(&mut self.s.settings)
                    .local_profile_names
                    .insert(new.to_string(), name);
                new
            }
        };
        if !self.s.profiles.contains_key(&with) {
            return Err(ActionError::NoProfile(with.to_string()));
        }
        if data_of(self.s, id) == data_of(self.s, &with) {
            return Ok(());
        }
        if sharing_profiles(self.s, id).is_empty() {
            let blank = self.create_profile("New Space", None, None, None)?;
            self.share_profile_data(&blank, id)?;
        }
        self.share_profile_data(id, &with)
    }

    pub(super) fn share_profile_data(
        &mut self,
        id: &ProfileId,
        with: &ProfileId,
    ) -> Result<(), ActionError> {
        let source = self
            .s
            .profiles
            .get(with)
            .ok_or_else(|| ActionError::NoProfile(with.to_string()))?;
        let data_id = source
            .data_id
            .clone()
            .unwrap_or_else(|| source.id.as_str().to_owned());
        if id == with || crate::profile_circles::data_of(self.s, id).as_ref() == Some(&data_id) {
            return Ok(());
        }
        let profiles = Arc::make_mut(&mut self.s.profiles);
        let profile = profiles
            .get_mut(id)
            .map(Arc::make_mut)
            .ok_or_else(|| ActionError::NoProfile(id.to_string()))?;
        profile.data_id = (data_id != id.as_str()).then_some(data_id);
        if self.s.settings.spaces_enabled {
            self.adopt_containers(id, with);
        }
        self.update_local_profile_names();
        self.out.changes.note(Topics::PROFILES, false);
        push_unique(&mut self.out.changes.profiles, id);
        Ok(())
    }
}
