use super::*;
use crate::profile_circles::{Destination, data_of, sharing_profiles};

impl Tx<'_> {
    pub(super) fn prune_profile_config(&mut self) {
        if !self.s.settings.spaces_enabled {
            return;
        }
        let owners: HashSet<_> = self
            .s
            .profiles
            .values()
            .map(|p| p.data_id.as_deref().unwrap_or(p.id.as_str()))
            .collect();
        let settings = Arc::make_mut(&mut self.s.settings);
        for map in [
            &mut settings.local_profile_names,
            &mut settings.local_profile_icons,
        ] {
            let old = map.len();
            map.retain(|id, _| owners.contains(id.as_str()));
            if map.len() != old {
                self.out.changes.note(Topics::SETTINGS, false);
            }
        }
    }

    pub(super) fn prepare_spaces(&mut self) {
        if self.s.settings.spaces_enabled {
            self.join_container_lists();
            self.prune_profile_config();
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
                self.out.changes.note(Topics::SETTINGS, false);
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
        let data_id =
            data_of(self.s, with).ok_or_else(|| ActionError::NoProfile(with.to_string()))?;
        if data_of(self.s, id).as_ref() == Some(&data_id) {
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
        self.prune_profile_config();
        self.out.changes.note(Topics::PROFILES, false);
        push_unique(&mut self.out.changes.profiles, id);
        Ok(())
    }
}
