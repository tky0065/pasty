//! Lecture du texte enrichi (RTF, HTML) pour l'aperçu : le texte, ses paragraphes et
//! ses styles de caractère (gras, italique, souligné, barré). Polices, tailles et
//! couleurs de la source sont ignorées : l'aperçu garde l'apparence du Panneau.

use std::ops::Range;

/// Styles de caractère qu'on garde.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
}

impl Style {
    fn is_plain(self) -> bool {
        self == Style::default()
    }
}

/// Un texte et les plages (en octets) qui portent un style.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StyledText {
    pub text: String,
    /// Plages triées, disjointes, jamais de style vide.
    pub spans: Vec<(Range<usize>, Style)>,
}

impl StyledText {
    fn push(&mut self, text: &str, style: Style) {
        if text.is_empty() {
            return;
        }
        let start = self.text.len();
        self.text.push_str(text);
        let end = self.text.len();
        if style.is_plain() {
            return;
        }
        match self.spans.last_mut() {
            Some((range, last)) if range.end == start && *last == style => range.end = end,
            _ => self.spans.push((start..end, style)),
        }
    }

    fn ends_with_newline(&self) -> bool {
        self.text.is_empty() || self.text.ends_with('\n')
    }

    /// Retire les fins de ligne et espaces de la fin, en raccourcissant les plages.
    fn trim_end(&mut self) {
        let len = self.text.trim_end().len();
        self.text.truncate(len);
        self.spans.retain_mut(|(range, _)| {
            range.end = range.end.min(len);
            range.start < range.end
        });
    }

    /// Garde au plus `max_chars` caractères.
    fn truncate_chars(&mut self, max_chars: usize) {
        if let Some((cut, _)) = self.text.char_indices().nth(max_chars) {
            self.text.truncate(cut);
            self.spans.retain_mut(|(range, _)| {
                range.end = range.end.min(cut);
                range.start < range.end
            });
        }
    }
}

/// Le texte stylé d'un document RTF, limité à `max_chars` caractères.
pub fn parse_rtf(rtf: &[u8], max_chars: usize) -> StyledText {
    let mut parser = Rtf {
        input: rtf,
        pos: 0,
        out: StyledText::default(),
        stack: Vec::new(),
        state: RtfState::default(),
        high_surrogate: None,
        max_bytes: max_chars.saturating_mul(4),
    };
    parser.run();
    let mut out = parser.out;
    out.trim_end();
    out.truncate_chars(max_chars);
    out
}

#[derive(Debug, Clone, Copy)]
struct RtfState {
    style: Style,
    /// Groupe ignoré (table des polices, image, `\*`…).
    skip: bool,
    /// Nombre de caractères de repli qui suivent `\uN`.
    uc: usize,
}

impl Default for RtfState {
    fn default() -> Self {
        RtfState {
            style: Style::default(),
            skip: false,
            uc: 1,
        }
    }
}

struct Rtf<'a> {
    input: &'a [u8],
    pos: usize,
    out: StyledText,
    stack: Vec<RtfState>,
    state: RtfState,
    /// Au-delà, la suite n'apparaîtrait pas dans l'aperçu.
    max_bytes: usize,
    /// Première moitié d'un caractère hors du plan de base (`\u-10179`), en attente.
    high_surrogate: Option<u32>,
}

/// Groupes dont le contenu n'est pas du texte.
const RTF_SKIPPED: [&str; 14] = [
    "fonttbl",
    "colortbl",
    "stylesheet",
    "info",
    "pict",
    "header",
    "footer",
    "headerl",
    "headerr",
    "footerl",
    "footerr",
    "listtable",
    "listoverridetable",
    "object",
];

impl Rtf<'_> {
    fn run(&mut self) {
        let mut pending_skip = 0usize;
        while self.pos < self.input.len() && self.out.text.len() < self.max_bytes {
            let byte = self.input[self.pos];
            self.pos += 1;
            match byte {
                b'{' => self.stack.push(self.state),
                b'}' => {
                    if let Some(state) = self.stack.pop() {
                        self.state = state;
                    }
                }
                b'\\' => {
                    if let Some(text) = self.control(&mut pending_skip) {
                        self.emit(&text, &mut pending_skip);
                    }
                }
                b'\r' | b'\n' => {}
                _ => {
                    // Suite d'octets ordinaires, en une fois.
                    let start = self.pos - 1;
                    while self.pos < self.input.len()
                        && !matches!(self.input[self.pos], b'{' | b'}' | b'\\' | b'\r' | b'\n')
                    {
                        self.pos += 1;
                    }
                    // Les données d'une image (`\pict`) ou d'un groupe ignoré peuvent
                    // peser des mégaoctets : ne rien convertir pour rien.
                    if self.state.skip {
                        continue;
                    }
                    let text: String = self.input[start..self.pos]
                        .iter()
                        .map(|&b| cp1252(b))
                        .collect();
                    self.emit(&text, &mut pending_skip);
                }
            }
        }
    }

    /// Écrit du texte, après avoir sauté les caractères de repli d'un `\uN`.
    fn emit(&mut self, text: &str, pending_skip: &mut usize) {
        if self.state.skip {
            return;
        }
        let mut chars = text.chars();
        while *pending_skip > 0 && chars.next().is_some() {
            *pending_skip -= 1;
        }
        let rest = chars.as_str();
        self.out.push(rest, self.state.style);
    }

    /// Lit un mot de contrôle après `\` ; renvoie le texte qu'il produit.
    fn control(&mut self, pending_skip: &mut usize) -> Option<String> {
        let first = *self.input.get(self.pos)?;
        if !first.is_ascii_alphabetic() {
            self.pos += 1;
            return match first {
                b'\'' => {
                    let hex = self.input.get(self.pos..self.pos + 2)?;
                    self.pos += 2;
                    let byte = u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()?;
                    Some(cp1252(byte).to_string())
                }
                b'*' => {
                    self.state.skip = true;
                    None
                }
                b'~' => Some('\u{a0}'.to_string()),
                b'_' => Some('\u{2011}'.to_string()),
                b'-' => None,
                b'\n' | b'\r' => Some("\n".into()),
                other => Some((other as char).to_string()),
            };
        }
        let start = self.pos;
        while self
            .input
            .get(self.pos)
            .is_some_and(u8::is_ascii_alphabetic)
        {
            self.pos += 1;
        }
        let word = std::str::from_utf8(&self.input[start..self.pos]).unwrap_or_default();
        let num_start = self.pos;
        if self.input.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        while self.input.get(self.pos).is_some_and(u8::is_ascii_digit) {
            self.pos += 1;
        }
        let param: Option<i32> = std::str::from_utf8(&self.input[num_start..self.pos])
            .ok()
            .and_then(|n| n.parse().ok());
        if self.input.get(self.pos) == Some(&b' ') {
            self.pos += 1;
        }
        let on = param != Some(0);
        let style = &mut self.state.style;
        match word {
            "par" | "line" | "row" | "sect" | "page" => return Some("\n".into()),
            "tab" | "cell" => return Some("\t".into()),
            "b" => style.bold = on,
            "i" => style.italic = on,
            "ul" | "uld" | "uldb" | "ulw" => style.underline = on,
            "ulnone" => style.underline = false,
            "strike" | "striked" => style.strike = on,
            "plain" => *style = Style::default(),
            "uc" => self.state.uc = param.unwrap_or(1).max(0) as usize,
            "u" => {
                let code = param.unwrap_or(0);
                let code = if code < 0 { code + 65_536 } else { code } as u32;
                *pending_skip = self.state.uc;
                let code = match (self.high_surrogate.take(), code) {
                    (_, 0xd800..=0xdbff) => {
                        self.high_surrogate = Some(code);
                        return None;
                    }
                    (Some(high), 0xdc00..=0xdfff) => {
                        0x10000 + ((high - 0xd800) << 10) + (code - 0xdc00)
                    }
                    (_, code) => code,
                };
                let ch = char::from_u32(code).unwrap_or('\u{fffd}');
                // Le texte du caractère passe avant le saut des replis qui le suivent.
                if !self.state.skip {
                    self.out.push(&ch.to_string(), self.state.style);
                }
                return None;
            }
            "emdash" => return Some("—".into()),
            "endash" => return Some("–".into()),
            "bullet" => return Some("•".into()),
            "lquote" => return Some("‘".into()),
            "rquote" => return Some("’".into()),
            "ldblquote" => return Some("“".into()),
            "rdblquote" => return Some("”".into()),
            word if RTF_SKIPPED.contains(&word) => self.state.skip = true,
            _ => {}
        }
        None
    }
}

/// Un octet de la page de code Windows-1252, que RTF utilise par défaut.
fn cp1252(byte: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    match byte {
        0x80..=0x9f => HIGH[usize::from(byte - 0x80)],
        _ => char::from(byte),
    }
}

/// Le texte stylé d'un fragment HTML, limité à `max_chars` caractères.
pub fn parse_html(html: &str, max_chars: usize) -> StyledText {
    let mut out = StyledText::default();
    let max_bytes = max_chars.saturating_mul(4);
    // Éléments ouverts et le style de chacun.
    let mut open: Vec<(String, Style)> = Vec::new();
    // Contenu ignoré (script, style…) jusqu'à la balise fermante de ce nom.
    let mut skip_until: Option<String> = None;
    let mut pre = 0usize;
    // Plus aucun `>` dans la suite : aucun `<` n'ouvre plus de balise.
    let mut no_more_tags = false;
    let mut rest = html;
    while !rest.is_empty() && out.text.len() < max_bytes {
        if let Some(after) = rest.strip_prefix("<!--") {
            rest = after.find("-->").map_or("", |end| &after[end + 3..]);
            continue;
        }
        if rest.starts_with('<')
            && !no_more_tags
            && let Some(end) = rest.find('>').or_else(|| {
                no_more_tags = true;
                None
            })
        {
            let tag = Tag::parse(&rest[1..end]);
            rest = &rest[end + 1..];
            let Some(tag) = tag else { continue };
            if let Some(name) = &skip_until {
                if tag.closing && &tag.name == name {
                    skip_until = None;
                }
                continue;
            }
            if tag.closing {
                if let Some(at) = open.iter().rposition(|(name, _)| *name == tag.name) {
                    open.truncate(at);
                }
                if tag.name == "pre" {
                    pre = pre.saturating_sub(1);
                }
                if is_block(&tag.name) {
                    new_line(&mut out);
                }
                continue;
            }
            match tag.name.as_str() {
                "script" | "style" | "head" | "title" | "template" | "noscript" => {
                    if !tag.self_closing {
                        skip_until = Some(tag.name);
                    }
                    continue;
                }
                "br" => {
                    out.push("\n", current(&open));
                    continue;
                }
                _ => {}
            }
            if is_block(&tag.name) {
                new_line(&mut out);
            }
            let mut style = current(&open);
            tag.apply(&mut style);
            if tag.name == "li" {
                out.push("• ", style);
            }
            if tag.name == "pre" {
                pre += 1;
            }
            if !tag.self_closing && !is_void(&tag.name) {
                open.push((tag.name, style));
            }
            continue;
        }
        // Texte jusqu'à la prochaine balise.
        // Un `<` sans `>` est du texte : la suite commence après lui.
        let end = match rest.strip_prefix('<') {
            _ if no_more_tags => rest.len(),
            Some(after) => after.find('<').map_or(rest.len(), |i| i + 1),
            None => rest.find('<').unwrap_or(rest.len()),
        };
        let (chunk, after) = rest.split_at(end);
        rest = after;
        if skip_until.is_some() {
            continue;
        }
        let text = decode_entities(chunk);
        let text = if pre > 0 {
            text
        } else {
            collapse_spaces(&text, out.ends_with_newline() || out.text.ends_with(' '))
        };
        out.push(&text, current(&open));
    }
    out.trim_end();
    out.truncate_chars(max_chars);
    out
}

fn current(open: &[(String, Style)]) -> Style {
    open.last().map(|(_, style)| *style).unwrap_or_default()
}

/// Commence une nouvelle ligne si la dernière n'est pas vide.
fn new_line(out: &mut StyledText) {
    if !out.ends_with_newline() {
        let len = out.text.trim_end_matches(' ').len();
        out.text.truncate(len);
        out.spans.retain_mut(|(range, _)| {
            range.end = range.end.min(len);
            range.start < range.end
        });
        out.text.push('\n');
    }
}

fn is_block(name: &str) -> bool {
    matches!(
        name,
        "p" | "div"
            | "li"
            | "ul"
            | "ol"
            | "tr"
            | "table"
            | "blockquote"
            | "pre"
            | "section"
            | "article"
            | "header"
            | "footer"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "hr"
            | "dt"
            | "dd"
    )
}

fn is_void(name: &str) -> bool {
    matches!(
        name,
        "br" | "img" | "meta" | "link" | "hr" | "input" | "col" | "wbr" | "source" | "area"
    )
}

/// Espaces et retours à la ligne réduits à un espace, comme le fait un navigateur.
fn collapse_spaces(text: &str, after_space: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = after_space;
    for ch in text.chars() {
        if ch.is_whitespace() && ch != '\u{a0}' {
            if !space {
                out.push(' ');
                space = true;
            }
        } else {
            out.push(ch);
            space = false;
        }
    }
    out
}

fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let decoded = rest[1..]
            .find(';')
            .filter(|&end| end <= 10)
            .and_then(|end| Some((entity(&rest[1..end + 1])?, end + 2)));
        match decoded {
            Some((ch, len)) => {
                out.push(ch);
                rest = &rest[len..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse().ok()?,
        };
        // `&#0;` ne doit pas glisser un caractère nul dans l'aperçu.
        return char::from_u32(code).filter(|&ch| ch != '\0');
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "eacute" => 'é',
        "egrave" => 'è',
        "agrave" => 'à',
        "ccedil" => 'ç',
        "hellip" => '…',
        "mdash" => '—',
        "ndash" => '–',
        "laquo" => '«',
        "raquo" => '»',
        "rsquo" => '’',
        "lsquo" => '‘',
        "rdquo" => '”',
        "ldquo" => '“',
        "bull" => '•',
        "euro" => '€',
        "copy" => '©',
        _ => return None,
    })
}

/// Une balise HTML lue : nom en minuscules et attribut `style`.
struct Tag {
    name: String,
    closing: bool,
    self_closing: bool,
    style: Option<String>,
}

impl Tag {
    fn parse(inside: &str) -> Option<Tag> {
        let inside = inside.trim();
        let (closing, inside) = match inside.strip_prefix('/') {
            Some(rest) => (true, rest.trim_start()),
            None => (false, inside),
        };
        if inside.starts_with('!') || inside.starts_with('?') {
            return None;
        }
        let self_closing = inside.ends_with('/');
        let name_end = inside
            .find(|c: char| c.is_whitespace() || c == '/')
            .unwrap_or(inside.len());
        let name = inside[..name_end].to_ascii_lowercase();
        if name.is_empty() {
            return None;
        }
        let style = attribute(&inside[name_end..], "style");
        Some(Tag {
            name,
            closing,
            self_closing,
            style,
        })
    }

    /// Le style que cet élément donne à son contenu.
    fn apply(&self, style: &mut Style) {
        match self.name.as_str() {
            "b" | "strong" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "th" | "dt" => {
                style.bold = true
            }
            "i" | "em" | "cite" | "var" | "dfn" => style.italic = true,
            "u" | "ins" => style.underline = true,
            "s" | "strike" | "del" => style.strike = true,
            _ => {}
        }
        let Some(css) = &self.style else { return };
        for declaration in css.split(';') {
            let Some((property, value)) = declaration.split_once(':') else {
                continue;
            };
            let value = value.trim().to_ascii_lowercase();
            let value = value.trim_end_matches("!important").trim_end();
            match property.trim().to_ascii_lowercase().as_str() {
                "font-weight" => {
                    style.bold = value == "bold"
                        || value == "bolder"
                        || value.parse::<u32>().is_ok_and(|weight| weight >= 600)
                }
                "font-style" => style.italic = value.starts_with("italic") || value == "oblique",
                "text-decoration" | "text-decoration-line" => {
                    if value.contains("underline") {
                        style.underline = true;
                    }
                    if value.contains("line-through") {
                        style.strike = true;
                    }
                    if value == "none" {
                        style.underline = false;
                        style.strike = false;
                    }
                }
                _ => {}
            }
        }
    }
}

/// La valeur de l'attribut `name` dans `attrs` (`  class="a" style='b'`).
fn attribute(attrs: &str, name: &str) -> Option<String> {
    let lower = attrs.to_ascii_lowercase();
    let mut from = 0;
    while let Some(found) = lower[from..].find(name) {
        let at = from + found;
        from = at + name.len();
        let before_ok = at == 0 || lower.as_bytes()[at - 1].is_ascii_whitespace();
        let rest = lower[from..].trim_start();
        if !before_ok || !rest.starts_with('=') {
            continue;
        }
        let value_start = attrs.len() - rest.len() + 1;
        let value = attrs[value_start..].trim_start();
        return Some(match value.chars().next()? {
            quote @ ('"' | '\'') => value[1..].split(quote).next()?.to_owned(),
            _ => value
                .split(|c: char| c.is_whitespace() || c == '>')
                .next()?
                .to_owned(),
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOLD: Style = Style {
        bold: true,
        italic: false,
        underline: false,
        strike: false,
    };
    const ITALIC: Style = Style {
        bold: false,
        italic: true,
        underline: false,
        strike: false,
    };

    /// Les morceaux stylés, pour comparer lisiblement.
    fn styled(text: &StyledText) -> Vec<(&str, Style)> {
        text.spans
            .iter()
            .map(|(range, style)| (&text.text[range.clone()], *style))
            .collect()
    }

    /// Ce que Pages et TextEdit mettent dans le presse-papiers (Cocoa RTF).
    const COCOA_RTF: &str = r"{\rtf1\ansi\ansicpg1252\cocoartf2761
\cocoatextscaling0\cocoaplatform0{\fonttbl\f0\fswiss\fcharset0 Helvetica;\f1\fswiss\fcharset0 Helvetica-Bold;}
{\colortbl;\red255\green255\blue255;}
{\*\expandedcolortbl;;}
\paperw11900\paperh16840\margl1440\margr1440\vieww11520\viewh8400\viewkind0
\pard\tx566\pardirnatural\partightenfactor0

\f0\fs24 \cf0 Le \b gras\b0 , l'\i italique\i0  et \ul soulign\'e9\ulnone .\
Deuxi\'e8me ligne \u8364 \'80\strike barr\'e9\strike0 }";

    #[test]
    fn cocoa_rtf_keeps_text_paragraphs_and_styles() {
        let text = parse_rtf(COCOA_RTF.as_bytes(), 1_000);
        assert_eq!(
            text.text,
            "Le gras, l'italique et souligné.\nDeuxième ligne €barré"
        );
        let underline = Style {
            underline: true,
            ..Style::default()
        };
        let strike = Style {
            strike: true,
            ..Style::default()
        };
        assert_eq!(
            styled(&text),
            vec![
                ("gras", BOLD),
                ("italique", ITALIC),
                ("souligné", underline),
                ("barré", strike)
            ]
        );
    }

    #[test]
    fn rtf_unicode_skips_its_fallback_and_groups_restore_the_style() {
        let text = parse_rtf(br"{\rtf1 {\b A\uc1\u233 e}B\u-10179?\u-8704?}", 100);
        assert_eq!(text.text, "AéB😀");
        assert_eq!(styled(&text), vec![("Aé", BOLD)]);
    }

    #[test]
    fn rtf_ignorable_groups_and_escapes() {
        let text = parse_rtf(
            br"{\rtf1{\*\generator Pages;}{\info{\title T}}a\{b\}c\\d\~e\emdash f\tab g}",
            100,
        );
        assert_eq!(text.text, "a{b}c\\d\u{a0}e—f\tg");
        assert!(text.spans.is_empty());
    }

    #[test]
    fn rtf_preview_is_limited() {
        let rtf = format!(r"{{\rtf1 {}}}", "x".repeat(10_000));
        assert_eq!(parse_rtf(rtf.as_bytes(), 50).text.len(), 50);
    }

    #[test]
    fn html_keeps_text_blocks_and_styles() {
        let html = r#"<html><head><style>p{color:red}</style><title>t</title></head>
            <body><!-- note --><h1>Titre</h1><p>Un <b>gras</b>   et
            <em>italique</em>&nbsp;&amp; <span style="font-weight: 700">fort</span>.</p>
            <ul><li>un</li><li>deux<br>suite</li></ul><script>alert(1)</script></body></html>"#;
        let text = parse_html(html, 1_000);
        assert_eq!(
            text.text,
            "Titre\nUn gras et italique\u{a0}& fort.\n• un\n• deux\nsuite"
        );
        assert_eq!(
            styled(&text),
            vec![
                ("Titre", BOLD),
                ("gras", BOLD),
                ("italique", ITALIC),
                ("fort", BOLD)
            ]
        );
    }

    #[test]
    fn google_docs_spans_and_entities() {
        let html = "<meta charset='utf-8'><b style=\"font-weight:normal;\" id=\"docs\">\
            <span style='font-style:italic;text-decoration:underline'>a&#233;&#x20AC;</span>\
            <span style=\"text-decoration:line-through\">b</span>&unknown; &lt;c&gt;</b>";
        let text = parse_html(html, 100);
        assert_eq!(text.text, "aé€b&unknown; <c>");
        let fancy = Style {
            italic: true,
            underline: true,
            ..Style::default()
        };
        let strike = Style {
            strike: true,
            ..Style::default()
        };
        assert_eq!(styled(&text), vec![("aé€", fancy), ("b", strike)]);
    }

    #[test]
    fn html_pre_keeps_spaces_and_preview_is_limited() {
        assert_eq!(parse_html("<pre>a  b\n c</pre>d", 100).text, "a  b\n c\nd");
        assert_eq!(parse_html(&"é".repeat(500), 10).text, "é".repeat(10));
        assert_eq!(parse_html("a < b", 100).text, "a < b");
    }

    #[test]
    fn a_huge_picture_is_skipped_quickly() {
        let mut rtf = b"{\\rtf1 {\\pict ".to_vec();
        rtf.extend(std::iter::repeat_n(b'a', 20_000_000));
        rtf.extend_from_slice(b"}Texte}");
        let started = std::time::Instant::now();
        assert_eq!(parse_rtf(&rtf, 100).text, "Texte");
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }

    #[test]
    fn many_unclosed_angle_brackets_stay_linear() {
        let html = "a<".repeat(200_000);
        let started = std::time::Instant::now();
        let styled = parse_html(&html, 1_000_000);
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
        assert_eq!(styled.text.matches('<').count(), 200_000);
    }

    #[test]
    fn important_weights_and_null_references() {
        let styled = parse_html(
            "<span style=\"font-weight: bold !important\">fort</span>&#0;",
            100,
        );
        assert_eq!(styled.text, "fort&#0;");
        assert!(styled.spans.iter().any(|(_, style)| style.bold));
    }
}
