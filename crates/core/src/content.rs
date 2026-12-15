//! Représentations d'un Élément et Type d'élément qu'on en déduit : texte, texte
//! enrichi, lien ou couleur.

use crate::ItemKind;

/// Type uniforme du texte brut (`NSPasteboardTypeString`), gardé dans le texte de
/// l'Élément.
pub const PLAIN_TEXT: &str = "public.utf8-plain-text";
/// Texte enrichi au format RTF (Pages, TextEdit, Mail…).
pub const RTF: &str = "public.rtf";
/// Texte enrichi au format HTML (navigateurs, Google Docs…).
pub const HTML: &str = "public.html";
/// Adresse d'un lien (Safari, barre d'adresse…).
pub const URL: &str = "public.url";

/// Représentations que pasty garde en plus du texte brut : celles qui portent la mise
/// en forme ou le lien. Les types privés des apps et les images n'en font pas partie.
pub const KEPT_REPRESENTATIONS: [&str; 3] = [RTF, HTML, URL];

/// Comment Coller un Élément.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PasteFormat {
    /// Toutes les Représentations : la mise en forme d'origine (⏎).
    #[default]
    Original,
    /// Coller sans mise en forme : le texte brut seul (⇧⏎).
    Plain,
}

/// Une des formes sous lesquelles un Élément a été copié, avec son contenu exact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Representation {
    /// Type uniforme du presse-papiers (`public.rtf`).
    pub uti: String,
    pub data: Vec<u8>,
}

impl Representation {
    pub fn new(uti: impl Into<String>, data: impl Into<Vec<u8>>) -> Representation {
        Representation {
            uti: uti.into(),
            data: data.into(),
        }
    }
}

/// Le Type d'élément d'une copie de texte (voir [`classify`]) : couleur, puis lien (le
/// texte entier en est un), puis texte enrichi (une Représentation RTF ou HTML
/// l'accompagne), sinon texte.
///
/// [`classify`]: crate::classify
pub fn detect_item_type(text: &str, representations: &[Representation]) -> ItemKind {
    if parse_color(text).is_some() {
        ItemKind::Color
    } else if link_domain(text).is_some() {
        ItemKind::Link
    } else if representations
        .iter()
        .any(|rep| rep.uti == RTF || rep.uti == HTML)
    {
        ItemKind::RichText
    } else {
        ItemKind::Text
    }
}

/// Une couleur, composantes de 0 à 255 et opacité de 0 à 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: f32,
}

impl Rgba {
    /// `#FF5733`, ou `#FF573380` quand elle n'est pas opaque.
    pub fn hex(self) -> String {
        let alpha = (self.a * 255.).round() as u8;
        if alpha == 255 {
            format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        } else {
            format!("#{:02X}{:02X}{:02X}{alpha:02X}", self.r, self.g, self.b)
        }
    }

    /// `rgb(255, 87, 51)`, ou `rgba(255, 87, 51, 0.5)` quand elle n'est pas opaque.
    pub fn css(self) -> String {
        if self.a >= 1. {
            format!("rgb({}, {}, {})", self.r, self.g, self.b)
        } else {
            let alpha = (self.a * 100.).round() / 100.;
            format!("rgba({}, {}, {}, {alpha})", self.r, self.g, self.b)
        }
    }
}

/// La couleur que le texte entier écrit, en hexadécimal (`#F53`, `#FF5733`, avec ou
/// sans opacité) ou en `rgb()` / `rgba()`. Espaces autour ignorés.
pub fn parse_color(text: &str) -> Option<Rgba> {
    let text = text.trim();
    // Une couleur tient en quelques dizaines de caractères : inutile de copier un long
    // texte pour le vérifier.
    if text.len() > MAX_COLOR_LEN {
        return None;
    }
    if let Some(hex) = text.strip_prefix('#') {
        return parse_hex(hex);
    }
    let lower = text.to_ascii_lowercase();
    let inner = lower
        .strip_prefix("rgba(")
        .or_else(|| lower.strip_prefix("rgb("))?
        .strip_suffix(')')?;
    parse_rgb_args(inner)
}

/// Plus long texte qui peut écrire une couleur (`rgba(255, 255, 255, 0.5)` et marges).
const MAX_COLOR_LEN: usize = 64;

fn parse_hex(hex: &str) -> Option<Rgba> {
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    // `#123`, `#404` ou `#2024` sont plus souvent un numéro (ticket, erreur, année)
    // qu'une couleur : en forme courte, il faut au moins une lettre.
    if hex.len() <= 4 && hex.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let digit = |i: usize| u8::from_str_radix(&hex[i..i + 1], 16).ok();
    let pair = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    let (r, g, b, a) = match hex.len() {
        3 | 4 => (
            digit(0)? * 17,
            digit(1)? * 17,
            digit(2)? * 17,
            if hex.len() == 4 { digit(3)? * 17 } else { 255 },
        ),
        6 | 8 => (
            pair(0)?,
            pair(2)?,
            pair(4)?,
            if hex.len() == 8 { pair(6)? } else { 255 },
        ),
        _ => return None,
    };
    Some(Rgba {
        r,
        g,
        b,
        a: f32::from(a) / 255.,
    })
}

/// `255, 87, 51`, `255 87 51`, `255, 87, 51, 0.5` ou `255 87 51 / 50%`.
fn parse_rgb_args(inner: &str) -> Option<Rgba> {
    let (channels, slash_alpha) = match inner.split_once('/') {
        Some((channels, alpha)) => (channels, Some(alpha)),
        None => (inner, None),
    };
    let parts: Vec<&str> = if channels.contains(',') {
        channels.split(',').map(str::trim).collect()
    } else {
        channels.split_whitespace().collect()
    };
    let (rgb, comma_alpha) = match (parts.len(), slash_alpha) {
        (3, _) => (&parts[..], None),
        (4, None) => (&parts[..3], Some(parts[3])),
        _ => return None,
    };
    let channel = |value: &str| -> Option<u8> {
        let number: f32 = value.parse().ok()?;
        (0. ..=255.).contains(&number).then(|| number.round() as u8)
    };
    let alpha = match slash_alpha.or(comma_alpha) {
        None => 1.,
        Some(value) => {
            let value = value.trim();
            let alpha = match value.strip_suffix('%') {
                Some(percent) => percent.parse::<f32>().ok()? / 100.,
                None => value.parse::<f32>().ok()?,
            };
            if !(0. ..=1.).contains(&alpha) {
                return None;
            }
            alpha
        }
    };
    Some(Rgba {
        r: channel(rgb[0])?,
        g: channel(rgb[1])?,
        b: channel(rgb[2])?,
        a: alpha,
    })
}

/// Le domaine du lien que le texte entier forme (`https://www.example.com/a` →
/// `example.com`) : hôte en minuscules, sans `www.`, identifiants ni port. `None` si le
/// texte n'est pas une seule adresse web.
pub fn link_domain(text: &str) -> Option<String> {
    let text = text.trim();
    if text.chars().any(char::is_whitespace) {
        return None;
    }
    let (scheme, rest) = text.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host_port = authority.rsplit('@').next().unwrap_or_default();
    let host = if let Some(bracketed) = host_port.strip_prefix('[') {
        // IPv6 : [::1]:8080
        format!("[{}]", bracketed.split(']').next()?)
    } else {
        host_port.split(':').next().unwrap_or_default().to_owned()
    };
    let host = host.to_lowercase();
    let valid = !host.is_empty()
        && !host.starts_with('.')
        && !host.ends_with('.')
        && (host.contains('.') || host == "localhost" || host.starts_with('['));
    if !valid {
        return None;
    }
    Some(host.strip_prefix("www.").unwrap_or(&host).to_owned())
}

/// Empreinte de tout le contenu d'une copie (FNV-1a 64 bits, stable d'une version à
/// l'autre) : le texte brut puis chaque autre Représentation, dans l'ordre de leur type.
/// Sans autre Représentation, elle vaut l'empreinte du texte seul ([`fingerprint`]).
///
/// [`fingerprint`]: crate::fingerprint
pub fn content_fingerprint(text: &str, representations: &[Representation]) -> i64 {
    let mut sorted: Vec<&Representation> = representations.iter().collect();
    sorted.sort_by(|a, b| a.uti.cmp(&b.uti).then_with(|| a.data.cmp(&b.data)));
    let mut hash = Fnv::new();
    hash.write(text.as_bytes());
    for rep in sorted {
        // Séparateur et longueurs : deux découpages différents ne se confondent pas.
        hash.write(&[0]);
        hash.write(&(rep.uti.len() as u64).to_le_bytes());
        hash.write(rep.uti.as_bytes());
        hash.write(&(rep.data.len() as u64).to_le_bytes());
        hash.write(&rep.data);
    }
    hash.finish()
}

/// Vrai si deux listes de Représentations ont le même contenu, dans n'importe quel ordre.
pub fn same_representations(a: &[Representation], b: &[Representation]) -> bool {
    fn sorted(reps: &[Representation]) -> Vec<(&str, &[u8])> {
        let mut reps: Vec<(&str, &[u8])> = reps
            .iter()
            .map(|rep| (rep.uti.as_str(), rep.data.as_slice()))
            .collect();
        reps.sort();
        reps
    }
    sorted(a) == sorted(b)
}

/// FNV-1a 64 bits.
pub(crate) struct Fnv(u64);

impl Fnv {
    pub(crate) fn new() -> Fnv {
        Fnv(0xcbf2_9ce4_8422_2325)
    }

    pub(crate) fn write(&mut self, bytes: &[u8]) {
        const PRIME: u64 = 0x0000_0100_0000_01b3;
        for byte in bytes {
            self.0 = (self.0 ^ u64::from(*byte)).wrapping_mul(PRIME);
        }
    }

    pub(crate) fn finish(&self) -> i64 {
        self.0 as i64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fingerprint;

    fn rgb(r: u8, g: u8, b: u8) -> Option<Rgba> {
        Some(Rgba { r, g, b, a: 1. })
    }

    #[test]
    fn hex_colors_are_recognised_in_every_length() {
        assert_eq!(parse_color("#FF5733"), rgb(255, 87, 51));
        assert_eq!(parse_color("  #ff5733\n"), rgb(255, 87, 51));
        assert_eq!(parse_color("#F53"), rgb(255, 85, 51));
        let half = parse_color("#FF573380").unwrap();
        assert_eq!((half.r, half.g, half.b), (255, 87, 51));
        assert!((half.a - 128. / 255.).abs() < 1e-6);
        assert_eq!(parse_color("#F538").unwrap().a, 136. / 255.);
    }

    #[test]
    fn rgb_colors_are_recognised_with_commas_spaces_and_alpha() {
        assert_eq!(parse_color("rgb(255, 87, 51)"), rgb(255, 87, 51));
        assert_eq!(parse_color("RGB(255,87,51)"), rgb(255, 87, 51));
        assert_eq!(parse_color("rgb(255 87 51)"), rgb(255, 87, 51));
        assert_eq!(parse_color("rgba(255, 87, 51, 0.5)").unwrap().a, 0.5);
        assert_eq!(parse_color("rgb(255 87 51 / 25%)").unwrap().a, 0.25);
    }

    #[test]
    fn things_that_merely_look_like_colors_are_not() {
        for text in [
            "#FF573",
            "#GG5733",
            "FF5733",
            "#",
            "# FF5733",
            "rgb(256, 0, 0)",
            "rgb(1, 2)",
            "rgba(1, 2, 3, 2)",
            "rgb(1, 2, 3",
            "la couleur #FF5733",
            "#FF5733 et #000",
        ] {
            assert_eq!(parse_color(text), None, "{text}");
        }
    }

    #[test]
    fn colors_are_written_back_as_hex_and_css() {
        let orange = parse_color("rgb(255, 87, 51)").unwrap();
        assert_eq!(orange.hex(), "#FF5733");
        assert_eq!(orange.css(), "rgb(255, 87, 51)");
        let half = parse_color("rgba(255, 87, 51, 0.5)").unwrap();
        assert_eq!(half.hex(), "#FF573380");
        assert_eq!(half.css(), "rgba(255, 87, 51, 0.5)");
    }

    #[test]
    fn a_url_gives_its_domain() {
        assert_eq!(
            link_domain("https://www.example.com/a/b?c#d").as_deref(),
            Some("example.com")
        );
        assert_eq!(
            link_domain(" http://Docs.Rust-Lang.org:8080 ").as_deref(),
            Some("docs.rust-lang.org")
        );
        assert_eq!(
            link_domain("https://user:pw@github.com/x").as_deref(),
            Some("github.com")
        );
        assert_eq!(
            link_domain("http://localhost:3000/").as_deref(),
            Some("localhost")
        );
        assert_eq!(link_domain("https://[::1]:8080/").as_deref(), Some("[::1]"));
    }

    #[test]
    fn text_that_is_not_a_single_web_address_is_not_a_link() {
        for text in [
            "voir https://example.com",
            "https://example.com et plus",
            "example.com",
            "ftp://example.com",
            "https://",
            "https:///chemin",
            "https://nodot/",
            "mailto:a@b.c",
        ] {
            assert_eq!(link_domain(text), None, "{text}");
        }
    }

    #[test]
    fn the_item_type_prefers_color_then_link_then_rich_text() {
        let rtf = [Representation::new(RTF, b"{\\rtf1 x}".to_vec())];
        let html = [Representation::new(HTML, b"<b>x</b>".to_vec())];
        let url = [Representation::new(URL, b"https://a.fr".to_vec())];
        assert_eq!(detect_item_type("#FF5733", &[]), ItemKind::Color);
        assert_eq!(detect_item_type("#FF5733", &rtf), ItemKind::Color);
        assert_eq!(detect_item_type("https://a.fr", &html), ItemKind::Link);
        assert_eq!(detect_item_type("https://a.fr", &url), ItemKind::Link);
        assert_eq!(detect_item_type("Bonjour", &rtf), ItemKind::RichText);
        assert_eq!(detect_item_type("Bonjour", &html), ItemKind::RichText);
        assert_eq!(detect_item_type("Bonjour", &url), ItemKind::Text);
        assert_eq!(detect_item_type("Bonjour", &[]), ItemKind::Text);
    }

    #[test]
    fn item_type_keys_round_trip() {
        for kind in [
            ItemKind::Text,
            ItemKind::RichText,
            ItemKind::Link,
            ItemKind::Color,
            ItemKind::Image,
            ItemKind::File,
        ] {
            assert_eq!(
                kind.is_text(),
                !matches!(kind, ItemKind::Image | ItemKind::File)
            );
            assert_eq!(ItemKind::from_key(kind.key()), kind);
        }
        assert_eq!(ItemKind::from_key("hologramme"), ItemKind::Text);
    }

    #[test]
    fn the_content_fingerprint_covers_every_representation() {
        let bold = Representation::new(RTF, b"{\\b x}".to_vec());
        let italic = Representation::new(RTF, b"{\\i x}".to_vec());
        let html = Representation::new(HTML, b"<b>x</b>".to_vec());
        // Sans autre Représentation : l'empreinte historique du texte.
        assert_eq!(content_fingerprint("x", &[]), fingerprint("x"));
        assert_ne!(
            content_fingerprint("x", std::slice::from_ref(&bold)),
            fingerprint("x")
        );
        assert_ne!(
            content_fingerprint("x", std::slice::from_ref(&bold)),
            content_fingerprint("x", &[italic])
        );
        // L'ordre du presse-papiers ne compte pas.
        assert_eq!(
            content_fingerprint("x", &[bold.clone(), html.clone()]),
            content_fingerprint("x", &[html, bold])
        );
    }

    #[test]
    fn representations_compare_in_any_order() {
        let a = Representation::new(RTF, b"r".to_vec());
        let b = Representation::new(HTML, b"h".to_vec());
        assert!(same_representations(
            &[a.clone(), b.clone()],
            &[b.clone(), a.clone()]
        ));
        assert!(!same_representations(
            std::slice::from_ref(&a),
            &[a.clone(), b]
        ));
        assert!(!same_representations(
            &[a],
            &[Representation::new(RTF, b"R".to_vec())]
        ));
        assert!(same_representations(&[], &[]));
    }

    #[test]
    fn short_numbers_after_a_hash_are_not_colors() {
        for text in ["#123", "#404", "#2024", "#1234"] {
            assert_eq!(parse_color(text), None, "{text}");
            assert_eq!(detect_item_type(text, &[]), ItemKind::Text, "{text}");
        }
        assert!(parse_color("#1a3").is_some());
        assert!(parse_color("#112233").is_some());
    }

    #[test]
    fn a_long_text_is_never_a_color() {
        let long = format!("rgb(1, 2, 3){}", " ".repeat(10)) + &"x".repeat(100);
        assert_eq!(parse_color(&long), None);
    }
}
