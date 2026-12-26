//! Each entry embeds one complete, offline project and its own rendered PDF.
//! See licenses/Templates.txt for provenance and adaptation notes.
pub const CATEGORIES: &[&str] = &[
    "Academic",
    "Reports",
    "Professional",
    "Education",
    "Presentations",
    "Posters",
    "Vietnamese",
];

pub struct Template {
    pub id: &'static str,
    pub category: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    keywords: &'static str,
    pub source: &'static str,
    pub files: &'static [(&'static str, &'static [u8])],
    pub preview: &'static [u8],
}

/// Resolve unaccented queries such as "luan van" and "ly lich" in Vietnamese
/// titles and paths. Both precomposed and decomposed names should match.
pub fn search_key(text: &str) -> String {
    use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};
    let mut latin = false;
    let mut key = String::new();
    for ch in text.to_lowercase().nfd() {
        if is_combining_mark(ch) && latin {
            continue;
        }
        latin = ch.is_ascii_alphabetic() || ch == 'đ';
        key.push(if ch == 'đ' { 'd' } else { ch });
    }
    key
}

impl Template {
    pub fn matches(&self, query: &str) -> bool {
        if query.trim().is_empty() {
            return true;
        }
        let text = search_key(&format!(
            "{} {} {} {} {}",
            self.name, self.description, self.category, self.id, self.keywords
        ));
        search_key(query)
            .split_whitespace()
            .all(|term| text.contains(term))
    }
}

macro_rules! template {
    ($id:literal, $category:literal, $name:literal, $description:literal, $keywords:literal $(, $file:literal)*) => {
        Template {
            id: $id,
            category: $category,
            name: $name,
            description: $description,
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
        "Academic",
        "Two-column Paper",
        "A two-column article with a full-width figure, equations and references.",
        "paper research article journal bài báo hai cột",
        "figures/Dummy_fig.png"
    ),
    template!(
        "thesis",
        "Academic",
        "University Thesis",
        "A title page, front matter, separate chapter files and a BibTeX bibliography.",
        "report university dissertation luận văn luận án",
        "chapters/Introduction.tex",
        "Bibliography.bib",
        "Logo.png"
    ),
    template!(
        "beamer",
        "Presentations",
        "Presentation",
        "Beamer slides in the Madrid theme with sample tables, lists and equations.",
        "presentation slides Madrid thuyết trình bài trình chiếu"
    ),
    template!(
        "minimal-cv",
        "Professional",
        "Minimal CV",
        "A compact CV with sections for skills, experience and education.",
        "minimal résumé curriculum vitae hồ sơ xin việc cv tối giản"
    ),
    template!(
        "vietnamese-report",
        "Vietnamese",
        "Báo cáo học phần",
        "A Vietnamese course report with a cover page, figure and table.",
        "báo cáo tiếng Việt UIT university report"
    ),
    template!(
        "research-article",
        "Academic",
        "Research Article",
        "A single-column article with an abstract and author–year citations from BibTeX.",
        "research paper journal article natbib bài báo nghiên cứu",
        "references.bib"
    ),
    template!(
        "research-proposal",
        "Academic",
        "Research Proposal",
        "An outline for the literature review, methodology, research plan and resources.",
        "proposal planning đề cương nghiên cứu"
    ),
    template!(
        "technical-report",
        "Reports",
        "Technical Report",
        "An engineering report with an abstract, tables, appendices and references.",
        "engineering IEEEtran báo cáo kỹ thuật"
    ),
    template!(
        "lab-report",
        "Reports",
        "Lab Report",
        "A short lab report with a title page, problem outline and conclusion.",
        "experiment laboratory báo cáo thí nghiệm"
    ),
    template!(
        "resume",
        "Professional",
        "Résumé",
        "A résumé with employment history, publications and technical skills.",
        "résumé cv experience xin việc sơ yếu lý lịch"
    ),
    template!(
        "cover-letter",
        "Professional",
        "Cover Letter",
        "A one-page application letter with contact details and a dated header.",
        "application letter thư xin việc"
    ),
    template!(
        "homework",
        "Education",
        "Math Homework",
        "A problem set with numbered exercises, point values and space for solutions.",
        "assignment mathematics problems bài tập toán"
    ),
    template!(
        "lecture-notes",
        "Education",
        "Lecture Notes",
        "Course notes organized by semester with a table of contents and worked equations.",
        "lecture outline course notes physics ghi chú bài giảng"
    ),
    template!(
        "poster",
        "Posters",
        "Research Poster",
        "A landscape A0 poster with three columns for methods, results and references.",
        "academic research tikzposter landscape a0 áp phích nghiên cứu"
    ),
    template!(
        "vietnamese-cv",
        "Vietnamese",
        "Lý lịch khoa học",
        "A Vietnamese academic CV with education, research experience and publications.",
        "lý lịch khoa học tiếng Việt academic CV publications"
    ),
];
