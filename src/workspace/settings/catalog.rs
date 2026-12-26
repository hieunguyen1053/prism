//! Settings destinations are independent of their display names and order.
//! The tree, search results and ordinary pages all use this catalog.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Destination {
    Page(Page),
    Group(Group),
    Service(Service),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum Page {
    #[default]
    General,
    Editor,
    Compilation,
    Files,
    Integrations,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Group {
    Appearance,
    Font,
    Editing,
    Keys,
    Spelling,
    Compilation,
    Viewer,
    Navigation,
    Explorer,
    Patterns,
    History,
    Providers,
    References,
    VersionControl,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Service {
    ChatGpt,
    Api,
    Zotero,
    GitHub,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Field {
    Theme,
    Font,
    NoWrap,
    Format,
    Equations,
    Keys,
    Spelling,
    Compile,
    DarkPdf,
    Zoom,
    Hide,
    Patterns,
    Record,
    Size,
    Entries,
    MergeWindow,
    Exclude,
    Account(Service),
    GitSync,
    Git,
}

impl Page {
    pub const ALL: [Self; 5] = [
        Self::General,
        Self::Editor,
        Self::Compilation,
        Self::Files,
        Self::Integrations,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Editor => "Editor",
            Self::Compilation => "Compilation & PDF",
            Self::Files => "Files & History",
            Self::Integrations => "Integrations",
        }
    }

    pub fn groups(self) -> &'static [Group] {
        use Group::*;
        match self {
            Self::General => &[Appearance],
            Self::Editor => &[Font, Editing, Keys, Spelling],
            Self::Compilation => &[Compilation, Viewer, Navigation],
            Self::Files => &[Explorer, Patterns, History],
            Self::Integrations => &[Providers, References, VersionControl],
        }
    }
}

impl Group {
    pub fn page(self) -> Page {
        Page::ALL
            .into_iter()
            .find(|p| p.groups().contains(&self))
            .expect("group in Settings tree")
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Font => "Font & Layout",
            Self::Editing => "Editing",
            Self::Keys => "Keybindings",
            Self::Spelling => "Spell Check",
            Self::Compilation => "Compilation",
            Self::Viewer => "PDF Viewer",
            Self::Navigation => "Navigation",
            Self::Explorer => "File Explorer",
            Self::Patterns => "Exclusion Patterns",
            Self::History => "Local History",
            Self::Providers => "AI Providers",
            Self::References => "References",
            Self::VersionControl => "Version Control",
        }
    }

    pub(super) fn fields(self) -> &'static [Field] {
        use Field::*;
        match self {
            Self::Appearance => &[Theme],
            Self::Font => &[Font, NoWrap],
            Self::Editing => &[Format, Equations],
            Self::Keys => &[Keys],
            Self::Spelling => &[Spelling],
            Self::Compilation => &[Compile],
            Self::Viewer => &[DarkPdf],
            Self::Navigation => &[Zoom],
            Self::Explorer => &[Hide],
            Self::Patterns => &[Patterns],
            Self::History => &[Record, Size, Entries, MergeWindow, Exclude],
            Self::Providers => &[Account(Service::ChatGpt), Account(Service::Api)],
            Self::References => &[Account(Service::Zotero)],
            Self::VersionControl => &[Account(Service::GitHub), GitSync, Git],
        }
    }
}

impl Service {
    pub fn name(self) -> &'static str {
        match self {
            Self::ChatGpt => "ChatGPT",
            Self::Api => "OpenAI compatible",
            Self::Zotero => "Zotero",
            Self::GitHub => "GitHub",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::ChatGpt => "Use eligible requests included in your ChatGPT plan.",
            Self::Api => "Use a separate API key and billing account.",
            Self::Zotero => "Import and sync collections from your Zotero library.",
            Self::GitHub => "Import repositories and publish projects using your GitHub account.",
        }
    }

    pub fn group(self) -> Group {
        match self {
            Self::ChatGpt | Self::Api => Group::Providers,
            Self::Zotero => Group::References,
            Self::GitHub => Group::VersionControl,
        }
    }
}

impl Field {
    pub(super) fn visible(self, project: bool) -> bool {
        project || !matches!(self, Self::GitSync | Self::Git)
    }

    pub(super) fn labels(self) -> (&'static str, &'static str) {
        use Field::*;
        match self {
            Theme => (
                "Interface theme",
                "Choose Light, Dark, or System appearance.",
            ),
            Font => (
                "Editor font size",
                "Set the editor text size between 10 and 24.",
            ),
            NoWrap => (
                "No word wrap",
                "Keep long source lines on one line and scroll horizontally.",
            ),
            Format => (
                "Auto-formatting",
                "Indent each LaTeX command automatically as you type.",
            ),
            Equations => (
                "Equation previews",
                "Preview an equation when you hover over it.",
            ),
            Keys => ("Editor keymap", "Apply to the source editor only."),
            Spelling => (
                "Check spelling",
                "Use the system dictionary for LaTeX prose. Right-click an underlined word for suggestions.",
            ),
            Compile => (
                "Compile as you type",
                "Recompile the document automatically after edits.",
            ),
            DarkPdf => ("PDF Dark Mode", "Invert the colors of the PDF preview."),
            Zoom => (
                "PDF Zoom Shortcuts",
                "Zoom the PDF with keyboard shortcuts when the viewer is focused.",
            ),
            Hide => (
                "Hide matching files",
                "Hide files and folders that match the patterns below.",
            ),
            Patterns => ("Patterns", "One glob pattern per line."),
            Record => (
                "Enable Local History",
                "Keep saved versions of text files on this device. Find them in Files → Timeline.",
            ),
            Size => (
                "Max file size (KB)",
                "Skip text files larger than this limit.",
            ),
            Entries => (
                "Max entries",
                "Keep the newest versions of each file, including named entries.",
            ),
            MergeWindow => (
                "Merge window (seconds)",
                "Group nearby saves from the same source. Use 0 to keep each save.",
            ),
            Exclude => (
                "Exclude",
                "One glob per line, such as drafts/** or *.private.tex.",
            ),
            Account(service) => (service.name(), service.description()),
            GitSync => (
                "Git Sync",
                "Compare, pull and push changes with a remote repository.",
            ),
            Git => (
                "Advanced Git",
                "Manage changes, commits, branches and remotes in Tools → Version.",
            ),
        }
    }

    // Search only static UI text, never account data, secrets or live field values.
    pub(super) fn matches(self, group: Group, query: &str) -> bool {
        if query.is_empty() {
            return true;
        }
        let extra = match self {
            Self::Account(Service::ChatGpt) => {
                "Sign in Sign out Continue with ChatGPT Saved accounts Add account Enable plan Refresh Model Usage"
            }
            Self::Account(Service::Api) => {
                "Connection Protocol Base URL API key Forget key Model Fetch Use API Responses Chat Completions"
            }
            Self::Account(Service::Zotero) => {
                "Collections API key OAuth Validate Import Sync Disconnect"
            }
            Self::Account(Service::GitHub) => "Sign in OAuth client ID Disconnect Copy code",
            Self::Theme => "Light Dark System",
            Self::Keys => "Default Vim Emacs",
            Self::Patterns => "Reset",
            _ => "",
        };
        let (name, note) = self.labels();
        let terms = [group.page().name(), group.name(), name, note, extra]
            .join(" ")
            .to_lowercase();
        query.split_whitespace().all(|word| terms.contains(word))
    }
}

#[cfg(test)]
mod tests {
    use super::{Field, Group, Page, Service};

    #[test]
    fn routes_cover_every_page_and_service_once() {
        let mut groups = vec![];
        let mut fields = vec![];
        for page in Page::ALL {
            assert!(!page.groups().is_empty());
            for &group in page.groups() {
                assert!(!groups.contains(&group));
                groups.push(group);
                assert_eq!(group.page(), page);
                assert!(group.fields().iter().any(|f| f.visible(false)));
                for &field in group.fields() {
                    assert!(!fields.contains(&field));
                    fields.push(field);
                    if let Field::Account(service) = field {
                        assert_eq!(service.group(), group);
                    }
                }
            }
        }
        assert_eq!(
            fields
                .iter()
                .filter(|f| matches!(f, Field::Account(_)))
                .count(),
            4
        );
        assert!(!Field::Git.visible(false) && !Field::GitSync.visible(false));
        assert!(Field::Git.visible(true) && Field::GitSync.visible(true));
    }

    #[test]
    fn search_matches_across_groups_settings_and_service_actions() {
        assert!(Field::Record.matches(Group::History, "files history"));
        assert!(Field::Keys.matches(Group::Keys, "vim"));
        assert!(Field::Account(Service::Api).matches(Group::Providers, "base url"));
        assert!(Field::Account(Service::Zotero).matches(Group::References, "zotero oauth"));
        assert!(Field::Account(Service::Api).matches(Group::Providers, "forget key"));
        assert!(Field::Account(Service::ChatGpt).matches(Group::Providers, "sign out"));
        assert!(Field::Account(Service::Zotero).matches(Group::References, "collections"));
        assert!(!Field::Theme.matches(Group::Appearance, "api key"));
    }
}
