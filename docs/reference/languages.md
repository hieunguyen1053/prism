---
title: "Interface languages and Vietnamese documents"
description: "Change the language of Prism, check Vietnamese spelling and keep accents in a compiled PDF."
order: 6
status: published
---

## Change the interface language

Prism starts in English on a new installation, regardless of the language of your operating system. Open **Settings → General → Language → Interface language**. Choose a language by name or search for it. For example, type `tieng viet` to find **Tiếng Việt**. Menus and open windows update immediately. Your choice is saved on this computer and survives a restart.

![The interface language menu in General settings with a search field and English selected](/language-list.webp)

The available languages are English, Czech, Danish, German, Spanish, French, Italian, Dutch, Norwegian, Polish, Portuguese, Finnish, Swedish, Vietnamese, Turkish, Russian, Simplified Chinese, Japanese and Korean. You can search for commands by their English names in any interface language.

The interface language leaves your project files, document language, spell-checking dictionary and compiler output unchanged.

## Check Vietnamese spelling

Turn on **Settings → Editor → Spell Check → Check spelling**. Right-click an underlined word for suggestions. Choose a replacement to correct just that occurrence, or use Undo to restore it. Spell checking is off by default.

Prism uses the system spelling service on macOS and Windows, and the installed Enchant 2 service on Linux. If the service or its Vietnamese dictionary is missing, Prism skips Vietnamese checks. Prism does not download dictionaries.

The Vietnamese templates declare the document language with Babel. Chapter files inherit this setting from the main file. In a multilingual file, `\selectlanguage{vietnamese}` switches to Vietnamese and `\selectlanguage{english}` returns to the system dictionary. Without a declaration, Prism uses distinctive Vietnamese letters to identify lines of Vietnamese prose. A short phrase without accents may be ambiguous.

## Keep Vietnamese accents in a PDF

Choose **New → Vietnamese**. Select **Báo cáo học phần** for a course report or **Lý lịch khoa học** for an academic CV. Leave the optional AI instructions empty to open the editable example. Both templates use UTF-8 and accept accents entered as separate combining marks.

**Unreleased.** Keep [Tectonic selected](/docs/compilation/offline-compilers) for the Vietnamese templates. If pdfLaTeX reports an unsupported Unicode character such as `ạ`, switch the project back to Tectonic and recompile.

For a minimal document in Tectonic, try the following source.

```tex
\documentclass{article}
\ifdefined\XeTeXinputnormalization
  \XeTeXinputnormalization=1
\fi
\usepackage{babel}
\babelprovide[import,main]{vietnamese}

\begin{document}
Đường về Huế. \textbf{Tiếng Việt} và \textit{Đà Nẵng}.
\end{document}
```

Select **Recompile** and check the accents in the regular, bold and italic text.

## Fix a missing character

If Tectonic produces a PDF with missing characters, Prism displays the new PDF with a warning. Select the warning to open **Problems**. Look for the character, its Unicode value, the font name and the source line when available. The original compiler log is still available under **Raw logs**. Prism leaves the source untouched and you can still export the PDF.

1. In an older project, check whether `\usepackage[T1]{fontenc}` forces an encoding that loses Vietnamese characters. Remove it if appropriate for your project. Choose a Unicode font with Vietnamese coverage, such as Latin Modern.
2. For separately entered accents, use the normalization setting in the example before the document body. Tectonic normalizes the input during compilation. The text saved on disk stays as written.
3. Recompile and inspect the affected lines, including every font style you used. Changing the interface language or spelling dictionary cannot fix a font that lacks the required characters.
