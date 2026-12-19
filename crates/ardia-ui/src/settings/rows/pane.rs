use crate::primitives::icons::Icon;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pane {
    General,
    Profiles,
    Spaces,
    Tabs,
    Appearance,
    Automations,
    Plugins,
    Shortcuts,
    Advanced,
}

const SECTION_ALIASES: [(&str, Pane); 19] = [
    ("people", Pane::Profiles),
    ("manageprofile", Pane::Profiles),
    ("syncsetup", Pane::General),
    ("sync", Pane::General),
    ("privacy", Pane::General),
    ("addresses", Pane::Profiles),
    ("payments", Pane::Profiles),
    ("cards", Pane::Profiles),
    ("autofill", Pane::Profiles),
    ("passwords", Pane::Profiles),
    ("extensions", Pane::Profiles),
    ("sites", Pane::Profiles),
    ("sitesettings", Pane::Profiles),
    ("search", Pane::General),
    ("searchengines", Pane::General),
    ("airtraffic", Pane::Automations),
    ("livefolders", Pane::Automations),
    ("calendar", Pane::Automations),
    ("engines", Pane::Advanced),
];

impl Pane {
    pub fn from_section(section: &str) -> Option<Pane> {
        let section = section.to_lowercase();
        SECTION_ALIASES
            .iter()
            .find(|(alias, _)| *alias == section)
            .map(|(_, pane)| *pane)
            .or_else(|| {
                Pane::ALL
                    .into_iter()
                    .find(|pane| pane.title().eq_ignore_ascii_case(&section))
            })
    }

    pub const ALL: [Pane; 8] = [
        Pane::General,
        Pane::Profiles,
        Pane::Tabs,
        Pane::Appearance,
        Pane::Automations,
        Pane::Plugins,
        Pane::Shortcuts,
        Pane::Advanced,
    ];

    pub const fn title(self) -> &'static str {
        match self {
            Pane::General => "General",
            Pane::Profiles => "Profiles",
            Pane::Spaces => "Spaces",
            Pane::Tabs => "Tabs",
            Pane::Appearance => "Appearance",
            Pane::Automations => "Automations",
            Pane::Plugins => "Plugins",
            Pane::Shortcuts => "Shortcuts",
            Pane::Advanced => "Advanced",
        }
    }

    pub fn label(self) -> &'static str {
        crate::i18n::t(self.title())
    }

    pub const fn symbol(self) -> &'static str {
        match self {
            Pane::General => "gearshape.fill",
            Pane::Profiles => "person.2.fill",
            Pane::Spaces => "square.stack.3d.up.fill",
            Pane::Tabs => "square.on.square.fill",
            Pane::Appearance => "circle.lefthalf.filled",
            Pane::Automations => "wand.and.rays",
            Pane::Plugins => "puzzlepiece.fill",
            Pane::Shortcuts => "keyboard.fill",
            Pane::Advanced => "slider.horizontal.3",
        }
    }

    pub const fn icon(self) -> Icon {
        match self {
            Pane::General => Icon::Gear,
            Pane::Profiles => Icon::PersonPair,
            Pane::Spaces => Icon::Tabs,
            Pane::Tabs => Icon::Tabs,
            Pane::Appearance => Icon::HalfCircle,
            Pane::Automations => Icon::Wand,
            Pane::Plugins => Icon::Puzzle,
            Pane::Shortcuts => Icon::Keyboard,
            Pane::Advanced => Icon::Sliders,
        }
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

    pub fn index(self) -> usize {
        if self == Self::Spaces {
            return Self::ALL.len();
        }
        Pane::ALL.iter().position(|p| *p == self).unwrap_or(0)
    }
}
