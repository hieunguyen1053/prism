use super::*;
use gpui_component::input::Rope;

struct Symbol {
    glyph: &'static str,
    name: &'static str,
    command: &'static str,
    group: &'static str,
    package: Option<&'static str>,
}

const GROUPS: [&str; 6] = [
    "symbol.all",
    "symbol.greek",
    "symbol.operators",
    "symbol.relations",
    "symbol.arrows",
    "symbol.sets",
];
macro_rules! catalog {
    ($($group:literal => [$($glyph:literal $name:literal $command:literal $(+ $package:literal)?),+ $(,)?]),+ $(,)?)=>{
        &[$($(Symbol {glyph:$glyph,name:$name,command:concat!("\\",$command),group:$group,package:catalog!(@pkg $($package)?)},)+)+]
    };
    (@pkg)=>{None};
    (@pkg $package:literal)=>{Some($package)};
}

static SYMBOLS: &[Symbol] = catalog! {
    "symbol.greek"=>[
        "α" "symbol.alpha" "alpha", "β" "symbol.beta" "beta", "γ" "symbol.gamma" "gamma", "δ" "symbol.delta" "delta",
        "ϵ" "symbol.epsilon" "epsilon", "ε" "symbol.variant_epsilon" "varepsilon", "ζ" "symbol.zeta" "zeta", "η" "symbol.eta" "eta",
        "θ" "symbol.theta" "theta", "ϑ" "symbol.variant_theta" "vartheta", "ι" "symbol.iota" "iota", "κ" "symbol.kappa" "kappa",
        "λ" "symbol.lambda" "lambda", "μ" "symbol.mu" "mu", "ν" "symbol.nu" "nu", "ξ" "symbol.xi" "xi", "π" "symbol.pi" "pi",
        "ρ" "symbol.rho" "rho", "σ" "symbol.sigma" "sigma", "τ" "symbol.tau" "tau", "υ" "symbol.upsilon" "upsilon",
        "ϕ" "symbol.phi" "phi", "φ" "symbol.variant_phi" "varphi", "χ" "symbol.chi" "chi", "ψ" "symbol.psi" "psi", "ω" "symbol.omega" "omega",
        "Γ" "symbol.capital_gamma" "Gamma", "Δ" "symbol.capital_delta" "Delta", "Θ" "symbol.capital_theta" "Theta",
        "Λ" "symbol.capital_lambda" "Lambda", "Ξ" "symbol.capital_xi" "Xi", "Π" "symbol.capital_pi" "Pi",
        "Σ" "symbol.capital_sigma" "Sigma", "Υ" "symbol.capital_upsilon" "Upsilon", "Φ" "symbol.capital_phi" "Phi",
        "Ψ" "symbol.capital_psi" "Psi", "Ω" "symbol.capital_omega" "Omega"
    ],
    "symbol.operators"=>[
        "±" "symbol.plus_or_minus" "pm", "∓" "symbol.minus_or_plus" "mp", "×" "symbol.multiply" "times", "÷" "symbol.divide" "div",
        "⋅" "symbol.dot_product" "cdot", "⊗" "symbol.tensor_product" "otimes", "⊕" "symbol.direct_sum" "oplus",
        "∑" "symbol.summation" "sum", "∏" "symbol.product" "prod", "∫" "symbol.integral" "int",
        "∬" "symbol.double_integral" "iint" + "amsmath", "∭" "symbol.triple_integral" "iiint" + "amsmath",
        "∮" "symbol.contour_integral" "oint", "∂" "symbol.partial_derivative" "partial", "∇" "symbol.nabla" "nabla",
        "∞" "symbol.infinity" "infty", "∧" "symbol.logical_and" "land", "∨" "symbol.logical_or" "lor", "¬" "symbol.negation" "neg"
    ],
    "symbol.relations"=>[
        "≤" "symbol.less_than_or_equal" "leq", "≥" "symbol.greater_than_or_equal" "geq", "≠" "symbol.not_equal" "neq",
        "≈" "symbol.approximately_equal" "approx", "≡" "symbol.equivalent" "equiv", "∝" "symbol.proportional" "propto",
        "≅" "symbol.congruent" "cong", "≪" "symbol.much_less_than" "ll", "≫" "symbol.much_greater_than" "gg",
        "∼" "symbol.similar" "sim", "∴" "symbol.therefore" "therefore" + "amssymb", "∵" "symbol.because" "because" + "amssymb"
    ],
    "symbol.arrows"=>[
        "←" "symbol.left_arrow" "leftarrow", "→" "symbol.right_arrow" "rightarrow", "↔" "symbol.left_right_arrow" "leftrightarrow",
        "⇐" "symbol.double_left_arrow" "Leftarrow", "⇒" "symbol.implies" "Rightarrow", "⇔" "symbol.if_and_only_if" "Leftrightarrow",
        "↑" "symbol.up_arrow" "uparrow", "↓" "symbol.down_arrow" "downarrow", "↦" "symbol.maps_to" "mapsto"
    ],
    "symbol.sets"=>[
        "∈" "symbol.element_of" "in", "∉" "symbol.not_an_element_of" "notin", "∩" "symbol.intersection" "cap",
        "∪" "symbol.union" "cup", "⊂" "symbol.subset" "subset", "⊆" "symbol.subset_or_equal" "subseteq",
        "⊃" "symbol.superset" "supset", "⊇" "symbol.superset_or_equal" "supseteq", "∅" "symbol.empty_set" "emptyset",
        "∀" "symbol.for_all" "forall", "∃" "symbol.exists" "exists", "∄" "symbol.does_not_exist" "nexists" + "amssymb",
        "ℝ" "symbol.real_numbers" "mathbb{R}" + "amsfonts", "ℤ" "symbol.integers" "mathbb{Z}" + "amsfonts",
        "ℕ" "symbol.natural_numbers" "mathbb{N}" + "amsfonts", "ℂ" "symbol.complex_numbers" "mathbb{C}" + "amsfonts"
    ],
};

fn matches(query: &str, group: usize) -> Vec<&'static Symbol> {
    let raw = query.trim();
    let query = crate::i18n::search_key(raw);
    let mut result = SYMBOLS
        .iter()
        .filter(|s| {
            (group == 0 || GROUPS[group] == s.group)
                && (s.glyph == raw
                    || crate::i18n::search_key(tr!(s.name)).contains(&query)
                    || crate::i18n::text_in("en", s.name)
                        .to_lowercase()
                        .contains(&query)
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
        let input = input("input.symbol", w, cx);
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
            self.msg(tr!("symbols.changed"), true, cx);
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
                    .label(tr!(*name))
                    .toggled(i == state.group)
                    .when(i == state.group, |v| v.bg(p.selected).text_color(p.accent))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.symbols.group = i;
                        s.symbols.reset();
                        focus_input(&s.symbols.input, w, cx);
                        cx.notify()
                    })),
            );
        }
        let mut list = result_list("symbols", tr!("editor.symbols"))
            .overflow_y_scroll()
            .max_h(px(320.))
            .track_scroll(&state.scroll);
        let items = state.visible(cx);
        if items.is_empty() {
            list = list.child(
                center()
                    .py(px(24.))
                    .text_color(p.muted)
                    .child(tr!("symbols.empty")),
            )
        }
        for (i, symbol) in items.into_iter().enumerate() {
            list = list.child(
                result_row(("symbol", i), i == state.selected, p)
                    .aria_label(format!("{} · {}", tr!(symbol.name), symbol.command))
                    .h(px(42.))
                    .flex_shrink_0()
                    .px(px(10.))
                    .gap(px(10.))
                    .child(center().w(px(36.)).child(label(symbol.glyph, 22., 30.)))
                    .child(label(tr!(symbol.name), 14., 20.).truncate())
                    .child(spacer())
                    .when_some(symbol.package, |s, pkg| {
                        s.child(
                            label(tr!("symbols.requires", pkg = pkg), 12., 18.).text_color(p.muted),
                        )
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
        overlay().child(
            col()
                .id("symbols-dialog")
                .role(Role::Dialog)
                .aria_label(tr!("editor.symbols"))
                .w(px(620.))
                .max_w(relative(0.95))
                .bg(p.card)
                .rounded(px(DIALOG_RADIUS))
                .p(px(16.))
                .gap(px(10.))
                .shadow(panel_shadows().to_vec())
                .on_mouse_down_out(cx.listener(|s, _, w, cx| s.cancel_symbols(w, cx)))
                .child(
                    row()
                        .child(title(tr!("editor.symbols")))
                        .child(spacer())
                        .child(
                            icon_btn("close-symbols", "x", p)
                                .tooltip(tr!("common.close"))
                                .on_click(cx.listener(|s, _, w, cx| s.cancel_symbols(w, cx))),
                        ),
                )
                .child(search_field(&state.input, p))
                .child(filters)
                .child(list)
                .child(label(tr!("symbols.note"), 12., 18.).text_color(p.muted)),
        )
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
        for symbol in SYMBOLS {
            assert!(!symbol.command.contains('.'), "{}", symbol.command);
            assert_ne!(crate::i18n::text_in("en", symbol.name), symbol.name);
        }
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
