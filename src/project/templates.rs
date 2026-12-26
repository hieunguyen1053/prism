//! Each entry embeds one complete, offline project and its own rendered PDF.
//! See licenses/Templates.txt for provenance and adaptation notes.
pub const CATEGORIES: &[&str] = &[
    "template.academic",
    "template.reports",
    "template.professional",
    "template.education",
    "template.presentations",
    "template.posters",
    "template.vietnamese",
];

pub struct Template {
    pub id: &'static str,
    pub category: &'static str,
    name: &'static str,
    description: &'static str,
    keywords: &'static str,
    pub source: &'static str,
    pub files: &'static [(&'static str, &'static [u8])],
    pub preview: &'static [u8],
}

impl Template {
    pub fn name(&self) -> &'static str {
        tr!(self.name)
    }

    pub fn description(&self) -> &'static str {
        tr!(self.description)
    }

    pub fn matches(&self, query: &str) -> bool {
        if query.trim().is_empty() {
            return true;
        }
        let text = crate::i18n::search_key(&format!(
            "{} {} {} {} {} {} {} {}",
            self.name(),
            self.description(),
            tr!(self.category),
            crate::i18n::text_in("en", self.name),
            crate::i18n::text_in("en", self.category),
            crate::i18n::text_in("en", self.description),
            self.id,
            self.keywords
        ));
        crate::i18n::search_key(query)
            .split_whitespace()
            .all(|term| text.contains(term))
    }
}

macro_rules! template {
    ($id:literal, $category:literal, $label:literal, $keywords:literal $(, $file:literal)*) => {
        Template {
            id: $id,
            category: concat!("template.", $category),
            name: concat!("template.", $label),
            description: concat!("template.", $label, "_note"),
            keywords: $keywords,
            source: include_str!(concat!("../../assets/templates/", $id, "/main.tex")),
            files: &[$(($file, include_bytes!(concat!("../../assets/templates/", $id, "/", $file)))),*],
            preview: include_bytes!(concat!("../../assets/templates/", $id, ".pdf")),
        }
    };
}

// Home shows the first row in this order. Filtering never reorders the catalog.
pub static TEMPLATES: &[Template] = &[
    template!(
        "two-column",
        "academic",
        "two_column",
        "paper research article journal bài báo hai cột",
        "figures/Dummy_fig.png"
    ),
    template!(
        "thesis",
        "academic",
        "thesis",
        "report university dissertation luận văn luận án",
        "chapters/Introduction.tex",
        "Bibliography.bib",
        "Logo.png"
    ),
    template!(
        "beamer",
        "presentations",
        "beamer",
        "presentation slides Madrid thuyết trình"
    ),
    template!(
        "minimal-cv",
        "professional",
        "cv",
        "minimal résumé curriculum vitae hồ sơ xin việc"
    ),
    template!(
        "vietnamese-report",
        "vietnamese",
        "vi_report",
        "báo cáo tiếng Việt UIT university report"
    ),
    template!(
        "research-article",
        "academic",
        "paper",
        "research paper journal article natbib bài báo",
        "references.bib"
    ),
    template!(
        "research-proposal",
        "academic",
        "proposal",
        "proposal planning đề cương nghiên cứu"
    ),
    template!(
        "technical-report",
        "reports",
        "report",
        "engineering IEEEtran báo cáo kỹ thuật"
    ),
    template!(
        "lab-report",
        "reports",
        "lab",
        "experiment laboratory thí nghiệm"
    ),
    template!(
        "resume",
        "professional",
        "resume",
        "résumé cv experience xin việc"
    ),
    template!(
        "cover-letter",
        "professional",
        "letter",
        "application letter thư xin việc"
    ),
    template!(
        "homework",
        "education",
        "homework",
        "assignment mathematics problems bài tập toán"
    ),
    template!(
        "lecture-notes",
        "education",
        "lecture",
        "lecture outline course notes physics bài giảng"
    ),
    template!(
        "poster",
        "posters",
        "poster",
        "academic research tikzposter landscape a0 áp phích"
    ),
    template!(
        "vietnamese-cv",
        "vietnamese",
        "vi_cv",
        "lý lịch khoa học tiếng Việt academic CV publications"
    ),
];
