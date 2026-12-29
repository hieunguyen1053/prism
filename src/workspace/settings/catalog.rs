//! Settings destinations are independent of their order and translated names.
//! The tree, search results and ordinary pages all use this catalog.
use crate::i18n::{search_key, text_in};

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
    Language,
    Updates,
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
    Language,
    CheckUpdates,
    CheckNow,
    Font,
    NoWrap,
    Format,
    Equations,
    Keys,
    Spelling,
    Compile,
    Engine,
    MainDocument,
    StrictOffline,
    Packages,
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
    WebSearch,
    GitHubSync,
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

    pub fn key(self) -> &'static str {
        match self {
            Self::General => "settings.general",
            Self::Editor => "settings.editor",
            Self::Compilation => "settings.compilation_pdf",
            Self::Files => "settings.files_history",
            Self::Integrations => "settings.integrations",
        }
    }

    pub fn groups(self) -> &'static [Group] {
        use Group::*;
        match self {
            Self::General => &[Appearance, Language, Updates],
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

    pub fn key(self) -> &'static str {
        match self {
            Self::Appearance => "settings.appearance",
            Self::Language => "settings.language",
            Self::Updates => "updates.title",
            Self::Font => "settings.font_layout",
            Self::Editing => "settings.editing",
            Self::Keys => "settings.keys",
            Self::Spelling => "settings.spell_check",
            Self::Compilation => "settings.compilation",
            Self::Viewer => "settings.pdf",
            Self::Navigation => "settings.navigation",
            Self::Explorer => "settings.explorer",
            Self::Patterns => "settings.exclusions",
            Self::History => "history.title",
            Self::Providers => "settings.providers",
            Self::References => "settings.references",
            Self::VersionControl => "settings.version_control",
        }
    }

    pub(super) fn fields(self) -> &'static [Field] {
        use Field::*;
        match self {
            Self::Appearance => &[Theme],
            Self::Language => &[Language],
            Self::Updates => &[CheckUpdates, CheckNow],
            Self::Font => &[Font, NoWrap],
            Self::Editing => &[Format, Equations],
            Self::Keys => &[Keys],
            Self::Spelling => &[Spelling],
            Self::Compilation => &[Engine, MainDocument, Compile, StrictOffline, Packages],
            Self::Viewer => &[DarkPdf],
            Self::Navigation => &[Zoom],
            Self::Explorer => &[Hide],
            Self::Patterns => &[Patterns],
            Self::History => &[Record, Size, Entries, MergeWindow, Exclude],
            Self::Providers => &[Account(Service::ChatGpt), Account(Service::Api), WebSearch],
            Self::References => &[Account(Service::Zotero)],
            Self::VersionControl => &[Account(Service::GitHub), GitHubSync, Git],
        }
    }
}

impl Service {
    pub fn name(self, locale: &str) -> &'static str {
        match self {
            Self::ChatGpt => "ChatGPT",
            Self::Api => text_in(locale, "settings.compatible"),
            Self::Zotero => "Zotero",
            Self::GitHub => "GitHub",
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
        project
            || !matches!(
                self,
                Self::GitHubSync
                    | Self::Git
                    | Self::Engine
                    | Self::MainDocument
                    | Self::StrictOffline
                    | Self::Packages
            )
    }

    pub(super) fn labels(self, locale: &str) -> (&'static str, &'static str) {
        use Field::*;
        let (name, note) = match self {
            Theme => ("settings.theme", "settings.theme_note"),
            Language => ("settings.ui_language", "settings.language_note"),
            CheckUpdates => ("updates.automatic", "updates.note"),
            CheckNow => ("updates.check", "updates.title"),
            Font => ("settings.font", "settings.font_note"),
            NoWrap => ("settings.nowrap", "settings.nowrap_note"),
            Format => ("settings.format", "settings.format_note"),
            Equations => ("settings.equations", "settings.equations_note"),
            Keys => ("settings.keymap", "settings.keys_note"),
            Spelling => ("settings.spelling", "settings.spelling_note"),
            Compile => ("settings.compile", "settings.compile_note"),
            Engine => ("compiler.engine", "compiler.engine_note"),
            MainDocument => ("compiler.main", "compiler.main_note"),
            StrictOffline => ("compiler.offline", "compiler.offline_note"),
            Packages => ("compiler.packages", "compiler.packages_note"),
            DarkPdf => ("settings.dark_pdf", "settings.dark_pdf_note"),
            Zoom => ("settings.zoom", "settings.zoom_note"),
            Hide => ("settings.hide", "settings.hide_note"),
            Patterns => ("settings.patterns", "settings.patterns_note"),
            Record => ("history.enable", "history.note"),
            Size => ("history.max_size", "history.size_note"),
            Entries => ("history.max_entries", "history.entries_note"),
            MergeWindow => ("history.window", "history.window_note"),
            Exclude => ("history.exclude", "history.exclude_note"),
            WebSearch => ("settings.web_search", "settings.web_search_note"),
            Account(service) => {
                let note = match service {
                    Service::ChatGpt => "settings.plan_note",
                    Service::Api => "settings.api_note",
                    Service::Zotero => "hub.zotero_note",
                    Service::GitHub => "github.note",
                };
                return (service.name(locale), text_in(locale, note));
            }
            GitHubSync => ("hub.title", "hub.note"),
            Git => ("command.git", "hub.advanced_note"),
        };
        (text_in(locale, name), text_in(locale, note))
    }

    // Search only static UI text, never account data, secrets or live field values.
    pub(super) fn matches(self, group: Group, query: &str, locale: &str) -> bool {
        if query.is_empty() {
            return true;
        }
        let extra: &[&str] = match self {
            Self::Account(Service::ChatGpt) => &[
                "settings.sign_in",
                "settings.sign_out",
                "settings.account_select",
                "settings.enable_plan",
                "settings.refresh",
                "settings.plan",
                "chat.model",
                "chat.usage",
                "settings.account_add",
            ],
            Self::Account(Service::Api) => &[
                "settings.connection",
                "settings.protocol",
                "settings.base",
                "settings.forget",
                "settings.key_note",
                "input.model",
                "input.api_key",
                "chat.model",
                "settings.fetch",
                "settings.use_api",
            ],
            Self::Account(Service::Zotero) => &[
                "zotero.libraries",
                "zotero.search",
                "zotero.include_note",
                "zotero.agent",
                "zotero.agent_note",
                "zotero.main",
                "zotero.simple",
                "zotero.advanced",
                "input.zotero_key",
                "settings.oauth",
                "settings.validate",
                "github.disconnect",
            ],
            Self::Account(Service::GitHub) => &[
                "import.github",
                "input.github_client",
                "github.disconnect",
                "github.client",
                "github.copy",
            ],
            Self::Theme => &["settings.light", "settings.dark", "settings.system"],
            Self::Keys => &["chat.default"],
            Self::Patterns => &["settings.reset"],
            _ => &[],
        };
        let mut terms = match self {
            Self::Engine => "Tectonic XeLaTeX XeTeX pdfLaTeX LuaLaTeX ReTeX",
            Self::Keys => "Vim Emacs",
            Self::Account(Service::Api) => "Responses Chat Completions",
            Self::WebSearch => "web_search",
            Self::CheckNow => concat!("Prism ", env!("CARGO_PKG_VERSION")),
            _ => "",
        }
        .to_owned();
        for lang in [locale, "en"] {
            let (name, note) = self.labels(lang);
            for term in [
                text_in(lang, group.page().key()),
                text_in(lang, group.key()),
                name,
                note,
            ]
            .into_iter()
            .chain(extra.iter().map(|key| text_in(lang, key)))
            {
                terms.push(' ');
                terms.push_str(term);
            }
            if locale == "en" {
                break;
            }
        }
        let terms = search_key(&terms);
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
        assert!(!Field::Git.visible(false) && !Field::GitHubSync.visible(false));
        assert!(Field::Git.visible(true) && Field::GitHubSync.visible(true));
    }

    #[test]
    fn search_uses_translated_and_english_groups_and_fields() {
        assert!(Field::Language.matches(Group::Language, "ngon ngu", "vi"));
        assert!(Field::Language.matches(Group::Language, "language", "vi"));
        assert!(Field::Record.matches(Group::History, "files history", "vi"));
        assert!(Field::Keys.matches(Group::Keys, "vim", "ja"));
        assert!(Field::Account(Service::Api).matches(Group::Providers, "base url", "vi"));
        assert!(Field::WebSearch.matches(Group::Providers, "web_search", "vi"));
        assert!(Field::Account(Service::Zotero).matches(Group::References, "zotero oauth", "vi"));
        assert!(Field::Account(Service::Api).matches(Group::Providers, "forget key", "en"));
        assert!(Field::Account(Service::ChatGpt).matches(Group::Providers, "sign out", "en"));
        assert!(Field::Account(Service::Zotero).matches(
            Group::References,
            "main bibliography",
            "vi"
        ));
        assert!(!Field::Theme.matches(Group::Appearance, "api key", "en"));
    }
}
