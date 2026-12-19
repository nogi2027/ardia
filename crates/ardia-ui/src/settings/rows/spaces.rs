use super::*;

impl Pane {
    pub fn label(self) -> &'static str {
        crate::i18n::t(self.title())
    }

    pub fn index(self) -> usize {
        if self == Self::Spaces {
            return Self::ALL.len();
        }
        Pane::ALL.iter().position(|p| *p == self).unwrap_or(0)
    }

    pub fn workspace(spaces: bool) -> Self {
        if spaces { Self::Spaces } else { Self::Profiles }
    }

    pub fn visible(spaces: bool) -> impl Iterator<Item = Pane> {
        Self::ALL.into_iter().flat_map(move |pane| {
            (spaces && pane == Self::Profiles)
                .then_some(Self::Spaces)
                .into_iter()
                .chain(std::iter::once(pane))
        })
    }
}

impl Row {
    pub fn pane_for(&self, settings: &Settings) -> Pane {
        if settings.spaces_enabled
            && self.pane == Pane::Profiles
            && (self.section == "All profiles"
                || matches!(
                    self.id,
                    "profiles.profiles"
                        | "profiles.name"
                        | "profiles.icon"
                        | "profiles.syncThisProfile"
                        | "profiles.themeColor"
                        | "profiles.deleteProfile"
                        | "profiles.profileDownloadsFolder"
                        | "profiles.preloadPages"
                ))
        {
            Pane::Spaces
        } else {
            self.pane
        }
    }

    pub(super) fn workspace_visibility(&self, settings: &Settings) -> Option<bool> {
        Some(match self.id {
            "profiles.containers" | "profiles.containerIndicator" => settings.containers_enabled,
            "profiles.shareTopApps" | "profiles.clearBrowsingData" if settings.spaces_enabled => {
                false
            }
            "profiles.localName" | "profiles.identities" => settings.spaces_enabled,
            _ => return None,
        })
    }
}

pub(super) const IDENTITIES: Row = row(
    "profiles.identities",
    Profiles,
    "Profiles",
    "Profiles",
    Control::Custom(C::ProfileBar),
)
.keys("browsing identities logins");

pub(super) const LOCAL_NAME: Row = row("profiles.localName", Profiles, "This profile", "Profile name", Button("Rename…", Act::Command("settings:renameIdentity")))
        .explains("Spaces with this profile share logins, history and bookmarks. Its name syncs to linked devices with Spaces enabled.")
        .keys("spaces local profile name");

pub(super) const CONTAINERS_ENABLED: Row = row(
    "advanced.containersEnabled",
    Advanced,
    "Browsing",
    "Enable Containers",
    Toggle("containersEnabled"),
)
.explains("Keep separate sign-ins for selected tabs within a profile.")
.keys("containers cookies accounts");

pub(super) const SPACES_ENABLED: Row = row("advanced.spacesEnabled", Advanced, "Browsing", "Enable Spaces", Toggle("spacesEnabled"))
        .explains("Organise tabs into Spaces that can share a profile. Turning this off keeps all tabs and logins.")
        .keys("workspaces arc profiles spaces");
