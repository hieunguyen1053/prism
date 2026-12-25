use super::*;
use gpui_component::input::Rope;

struct Symbol {
    glyph: &'static str,
    name: &'static str,
    command: &'static str,
    group: &'static str,
    package: Option<&'static str>,
}

const GROUPS: [&str; 6] = ["All", "Greek", "Operators", "Relations", "Arrows", "Sets"];
macro_rules! catalog {
    ($($group:literal => [$($glyph:literal $name:literal $command:literal $(+ $package:literal)?),+ $(,)?]),+ $(,)?)=>{
        &[$($(Symbol {glyph:$glyph,name:$name,command:concat!("\\",$command),group:$group,package:catalog!(@pkg $($package)?)},)+)+]
    };
    (@pkg)=>{None};
    (@pkg $package:literal)=>{Some($package)};
}

static SYMBOLS: &[Symbol] = catalog! {
    "Greek"=>[
        "α" "Alpha" "alpha", "β" "Beta" "beta", "γ" "Gamma" "gamma", "δ" "Delta" "delta",
        "ϵ" "Epsilon" "epsilon", "ε" "Variant epsilon" "varepsilon", "ζ" "Zeta" "zeta", "η" "Eta" "eta",
        "θ" "Theta" "theta", "ϑ" "Variant theta" "vartheta", "ι" "Iota" "iota", "κ" "Kappa" "kappa",
        "λ" "Lambda" "lambda", "μ" "Mu" "mu", "ν" "Nu" "nu", "ξ" "Xi" "xi", "π" "Pi" "pi",
        "ρ" "Rho" "rho", "σ" "Sigma" "sigma", "τ" "Tau" "tau", "υ" "Upsilon" "upsilon",
        "ϕ" "Phi" "phi", "φ" "Variant phi" "varphi", "χ" "Chi" "chi", "ψ" "Psi" "psi", "ω" "Omega" "omega",
        "Γ" "Capital gamma" "Gamma", "Δ" "Capital delta" "Delta", "Θ" "Capital theta" "Theta",
        "Λ" "Capital lambda" "Lambda", "Ξ" "Capital xi" "Xi", "Π" "Capital pi" "Pi",
        "Σ" "Capital sigma" "Sigma", "Υ" "Capital upsilon" "Upsilon", "Φ" "Capital phi" "Phi",
        "Ψ" "Capital psi" "Psi", "Ω" "Capital omega" "Omega"
    ],
    "Operators"=>[
        "±" "Plus or minus" "pm", "∓" "Minus or plus" "mp", "×" "Multiply" "times", "÷" "Divide" "div",
        "⋅" "Dot product" "cdot", "⊗" "Tensor product" "otimes", "⊕" "Direct sum" "oplus",
        "∑" "Summation" "sum", "∏" "Product" "prod", "∫" "Integral" "int",
        "∬" "Double integral" "iint" + "amsmath", "∭" "Triple integral" "iiint" + "amsmath",
        "∮" "Contour integral" "oint", "∂" "Partial derivative" "partial", "∇" "Nabla" "nabla",
        "∞" "Infinity" "infty", "∧" "Logical and" "land", "∨" "Logical or" "lor", "¬" "Negation" "neg"
    ],
    "Relations"=>[
        "≤" "Less than or equal" "leq", "≥" "Greater than or equal" "geq", "≠" "Not equal" "neq",
        "≈" "Approximately equal" "approx", "≡" "Equivalent" "equiv", "∝" "Proportional" "propto",
        "≅" "Congruent" "cong", "≪" "Much less than" "ll", "≫" "Much greater than" "gg",
        "∼" "Similar" "sim", "∴" "Therefore" "therefore" + "amssymb", "∵" "Because" "because" + "amssymb"
    ],
    "Arrows"=>[
        "←" "Left arrow" "leftarrow", "→" "Right arrow" "rightarrow", "↔" "Left right arrow" "leftrightarrow",
        "⇐" "Double left arrow" "Leftarrow", "⇒" "Implies" "Rightarrow", "⇔" "If and only if" "Leftrightarrow",
        "↑" "Up arrow" "uparrow", "↓" "Down arrow" "downarrow", "↦" "Maps to" "mapsto"
    ],
    "Sets"=>[
        "∈" "Element of" "in", "∉" "Not an element of" "notin", "∩" "Intersection" "cap",
        "∪" "Union" "cup", "⊂" "Subset" "subset", "⊆" "Subset or equal" "subseteq",
        "⊃" "Superset" "supset", "⊇" "Superset or equal" "supseteq", "∅" "Empty set" "emptyset",
        "∀" "For all" "forall", "∃" "Exists" "exists", "∄" "Does not exist" "nexists" + "amssymb",
        "ℝ" "Real numbers" "mathbb{R}" + "amsfonts", "ℤ" "Integers" "mathbb{Z}" + "amsfonts",
        "ℕ" "Natural numbers" "mathbb{N}" + "amsfonts", "ℂ" "Complex numbers" "mathbb{C}" + "amsfonts"
    ],
};

fn matches(query: &str, group: usize) -> Vec<&'static Symbol> {
    let raw = query.trim();
    let query = raw.to_lowercase();
    let mut result = SYMBOLS
        .iter()
        .filter(|s| {
            (group == 0 || GROUPS[group] == s.group)
                && (s.glyph == raw
                    || s.name.to_lowercase().contains(&query)
                    || s.command.to_lowercase().contains(&query))
        })
        .collect::<Vec<_>>();
    result.sort_by_key(|s| !(s.command == raw || s.glyph == raw || s.command[1..] == *raw));
    result
}

pub(in crate::workspace) struct Symbols {
    input: Entity<InputState>,
    group: usize,
    selected: usize,
    scroll: ScrollHandle,
    target: Option<(EntityId, Range<usize>, Rope)>,
}

impl Symbols {
    pub fn new(w: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let input = input("Name, symbol or LaTeX command…", w, cx);
        cx.subscribe_in(&input, w, |s, _, event: &InputEvent, w, cx| {
            if s.dialog != Some(Dialog::Symbols) {
                return;
            }
            match event {
                InputEvent::Change => s.symbols.reset(),
                InputEvent::PressEnter { .. } => {
                    if let Some(symbol) = s.symbols.visible(cx).get(s.symbols.selected) {
                        s.insert_symbol(symbol, w, cx)
                    }
                }
                _ => return,
            }
            cx.notify()
        })
        .detach();
        Self {
            input,
            group: 0,
            selected: 0,
            scroll: ScrollHandle::new(),
            target: None,
        }
    }
    fn reset(&mut self) {
        self.selected = 0;
        self.scroll.set_offset(point(px(0.), px(0.)));
    }
    fn visible(&self, cx: &App) -> Vec<&'static Symbol> {
        matches(&value(&self.input, cx), self.group)
    }

    pub fn step(&mut self, by: isize, cx: &App) {
        let count = self.visible(cx).len();
        if count > 0 {
            self.selected = (self.selected as isize + by).rem_euclid(count as isize) as usize;
            self.scroll.scroll_to_item(self.selected);
        }
    }
}

impl Workspace {
    pub(in crate::workspace) fn start_symbols(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(editor) = self.active_editor() else {
            return false;
        };
        let ed = editor.read(cx);
        self.symbols.target = Some((editor.entity_id(), ed.selected_range(), ed.text().clone()));
        self.symbols.group = 0;
        self.symbols.reset();
        set_input(&self.symbols.input, "", w, cx);
        focus_input(&self.symbols.input, w, cx);
        true
    }

    pub(in crate::workspace) fn cancel_symbols(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.symbols.target = None;
        self.dismiss(w, cx);
        if let Some(ed) = self.active_editor() {
            ed.focus_handle(cx).focus(w, cx)
        }
    }

    fn insert_symbol(&mut self, symbol: &Symbol, w: &mut Window, cx: &mut Context<Self>) {
        let Some((id, range, source)) = self.symbols.target.take() else {
            return;
        };
        self.cancel_symbols(w, cx);
        if !self
            .active_editor()
            .is_some_and(|e| e.entity_id() == id && e.read(cx).text() == &source)
        {
            self.msg(
                "The source changed. Select the insertion point again.",
                true,
                cx,
            );
            return;
        }
        let mut command = symbol.command.to_owned();
        if !command.ends_with('}')
            && source
                .slice(range.end..)
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic())
        {
            command.push_str("{}");
        }
        let at = range.start + command.len();
        self.replace(range, command, Some(at..at), w, cx);
    }

    pub(in crate::workspace) fn symbols_card(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let state = &self.symbols;
        let mut filters = row().gap(px(3.));
        for (i, name) in GROUPS.iter().enumerate() {
            filters = filters.child(
                button(("symbol-group", i))
                    .label(*name)
                    .when(i == state.group, |v| v.bg(p.active))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.symbols.group = i;
                        s.symbols.reset();
                        focus_input(&s.symbols.input, w, cx);
                        cx.notify()
                    })),
            );
        }
        let mut list = col()
            .id("symbols")
            .overflow_y_scroll()
            .max_h(px(320.))
            .track_scroll(&state.scroll);
        let items = state.visible(cx);
        if items.is_empty() {
            list = list.child(
                center()
                    .py(px(24.))
                    .text_color(p.muted)
                    .child("No matching symbols"),
            )
        }
        for (i, symbol) in items.into_iter().enumerate() {
            list = list.child(
                row()
                    .id(("symbol", i))
                    .h(px(42.))
                    .flex_shrink_0()
                    .px(px(10.))
                    .gap(px(10.))
                    .rounded(px(8.))
                    .when(i == state.selected, |r| r.bg(p.active))
                    .cursor_pointer()
                    .hover(move |r| r.bg(p.hover))
                    .child(center().w(px(36.)).child(label(symbol.glyph, 22., 30.)))
                    .child(label(symbol.name, 14., 20.).truncate())
                    .child(spacer())
                    .when_some(symbol.package, |s, pkg| {
                        s.child(label(format!("Requires {pkg}"), 12., 18.).text_color(p.muted))
                    })
                    .child(
                        label(symbol.command, 13., 18.)
                            .w(px(142.))
                            .font_family(MONO)
                            .text_color(p.secondary),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| s.insert_symbol(symbol, w, cx))),
            );
        }
        overlay().child(col().w(px(620.)).max_w(relative(0.95)).bg(p.card).rounded(px(18.)).p(px(16.)).gap(px(10.)).shadow(panel_shadows().to_vec())
            .on_mouse_down_out(cx.listener(|s,_,w,cx|s.cancel_symbols(w,cx)))
            .child(row().child(title("Math symbols")).child(spacer()).child(icon_btn("close-symbols","x",p).on_click(cx.listener(|s,_,w,cx|s.cancel_symbols(w,cx)))))
            .child(field(&state.input,p)).child(filters).child(list)
            .child(label("Enter inserts the selected command. Add any required package in the preamble.",12.,18.).text_color(p.muted)))
    }
}

#[cfg(test)]
mod tests {
    use super::{SYMBOLS, matches};
    #[test]
    fn glyph_name_command_and_category() {
        for q in ["alpha", "α", r"\alpha"] {
            assert_eq!(matches(q, 0)[0].command, r"\alpha");
        }
        assert_eq!(matches(r"\Gamma", 0)[0].glyph, "Γ");
        assert!(matches("alpha", 2).is_empty());
        assert_eq!(matches("∴", 0)[0].package, Some("amssymb"));
        assert_eq!(matches("real numbers", 5)[0].command, r"\mathbb{R}");
        let names = SYMBOLS
            .iter()
            .map(|s| s.command)
            .collect::<std::collections::HashSet<_>>();
        assert_eq!(names.len(), SYMBOLS.len());
    }
}

#[cfg(feature = "visual-tests")]
impl Workspace {
    pub(in crate::workspace) async fn exercise_symbols(
        d: &mut crate::exercise::Driver<'_, Self>,
    ) -> Result<()> {
        let original = d.read(|s, _| s.active_tab().unwrap().syntax.text.clone())?;
        d.change(|s, w, cx| s.replace(0..original.len(), "$x$".into(), Some(1..2), w, cx))?;
        d.key("cmd-shift-l").await?;
        d.type_text("integral").await?;
        d.shot("symbol-palette")?;
        d.key("escape").await?;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().syntax.text == "$x$")?,
            "Cancel symbol"
        );
        d.key("cmd-shift-l").await?;
        d.type_text("alpha").await?;
        d.key("enter").await?;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().syntax.text == r"$\alpha$")?,
            "Replace selected math"
        );
        d.key("cmd-z").await?;
        ensure!(
            d.read(|s, _| s.active_tab().unwrap().syntax.text == "$x$")?,
            "Undo symbol"
        );
        d.change(|s, w, cx| s.replace(0..3, original, Some(0..0), w, cx))?;
        Ok(())
    }
}
