//! Type d'élément d'une copie, limite de taille des binaires et vignettes d'images.

use std::io::Cursor;

use image::{ImageFormat, ImageReader};

/// La catégorie principale d'un Élément, déduite de ses Représentations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ItemKind {
    #[default]
    Text,
    /// Texte accompagné de sa mise en forme (RTF, HTML).
    RichText,
    /// Une adresse web seule.
    Link,
    /// Une couleur écrite en hexadécimal ou en `rgb()`.
    Color,
    Image,
    File,
}

impl ItemKind {
    /// Clé stable, pour la base.
    pub fn key(self) -> &'static str {
        match self {
            ItemKind::Text => "text",
            ItemKind::RichText => "rich_text",
            ItemKind::Link => "link",
            ItemKind::Color => "color",
            ItemKind::Image => "image",
            ItemKind::File => "file",
        }
    }

    /// Inverse de [`ItemKind::key`] ; un type inconnu (base d'une version future) se lit
    /// comme du texte, qui se colle toujours.
    pub fn from_key(key: &str) -> ItemKind {
        match key {
            "rich_text" => ItemKind::RichText,
            "link" => ItemKind::Link,
            "color" => ItemKind::Color,
            "image" => ItemKind::Image,
            "file" => ItemKind::File,
            _ => ItemKind::Text,
        }
    }

    /// Vrai pour un Élément fait de texte (brut, enrichi, lien, couleur) : il se colle
    /// et se cherche par son texte.
    pub fn is_text(self) -> bool {
        matches!(
            self,
            ItemKind::Text | ItemKind::RichText | ItemKind::Link | ItemKind::Color
        )
    }
}

/// Taille maximale d'un binaire gardé pour un Élément : 50 Mo (base 1 000). Au-delà, on
/// ne garde que la Représentation texte ou la référence du fichier.
pub const MAX_BINARY_BYTES: u64 = 50_000_000;

/// Vrai si un binaire de `len` octets peut être gardé.
pub fn keeps_binary(len: u64) -> bool {
    len <= MAX_BINARY_BYTES
}

/// Type d'élément retenu pour une copie, d'après ce que le presse-papiers contient :
/// des fichiers, une image, du texte brut.
///
/// - Des fichiers l'emportent : le Finder joint aussi leur icône et leurs noms en texte.
/// - Une image l'emporte sur un texte vide ou sur une simple adresse web (« Copier
///   l'image » d'un navigateur).
/// - Sinon le texte l'emporte : Word, Excel ou Keynote joignent un rendu image au texte.
/// - `None` : rien à capturer.
pub fn classify(has_files: bool, has_image: bool, text: Option<&str>) -> Option<ItemKind> {
    let text = text.filter(|text| !text.is_empty());
    if has_files {
        return Some(ItemKind::File);
    }
    match (has_image, text) {
        (true, None) => Some(ItemKind::Image),
        (true, Some(text)) if is_web_address(text) => Some(ItemKind::Image),
        (_, Some(_)) => Some(ItemKind::Text),
        (false, None) => None,
    }
}

/// Vrai pour une adresse web seule (sans espace), comme celle qu'un navigateur joint à
/// une image copiée.
fn is_web_address(text: &str) -> bool {
    let text = text.trim();
    (text.starts_with("https://") || text.starts_with("http://"))
        && !text.chars().any(char::is_whitespace)
}

/// Côté maximal d'une vignette, en pixels (le Panneau l'affiche à 20 pt au plus).
pub const THUMBNAIL_PIXELS: u32 = 128;

/// Vignette d'une image : un PNG de [`THUMBNAIL_PIXELS`] de côté au plus, et les
/// dimensions de l'image d'origine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thumbnail {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Décode `bytes` (PNG, TIFF ou JPEG) et en fait une vignette. `None` si l'image ne se
/// décode pas : l'Élément reste collable, sans vignette.
pub fn thumbnail(bytes: &[u8]) -> Option<Thumbnail> {
    let image = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    let (width, height) = (image.width(), image.height());
    let small = if width > THUMBNAIL_PIXELS || height > THUMBNAIL_PIXELS {
        image.thumbnail(THUMBNAIL_PIXELS, THUMBNAIL_PIXELS)
    } else {
        image
    };
    let mut png = Vec::new();
    small
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
        .ok()?;
    Some(Thumbnail { png, width, height })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, RgbaImage};

    fn encoded(width: u32, height: u32, format: ImageFormat) -> Vec<u8> {
        let image = DynamicImage::ImageRgba8(RgbaImage::new(width, height));
        let mut bytes = Vec::new();
        image
            .write_to(&mut Cursor::new(&mut bytes), format)
            .unwrap();
        bytes
    }

    #[test]
    fn kinds_round_trip_through_their_keys() {
        for kind in [ItemKind::Text, ItemKind::Image, ItemKind::File] {
            assert_eq!(ItemKind::from_key(kind.key()), kind);
        }
        assert_eq!(ItemKind::from_key("hologramme"), ItemKind::Text);
    }

    #[test]
    fn files_win_over_their_icon_and_names() {
        assert_eq!(
            classify(true, true, Some("rapport.pdf")),
            Some(ItemKind::File)
        );
        assert_eq!(classify(true, false, None), Some(ItemKind::File));
    }

    #[test]
    fn an_image_wins_over_no_text_or_a_web_address() {
        assert_eq!(classify(false, true, None), Some(ItemKind::Image));
        assert_eq!(classify(false, true, Some("")), Some(ItemKind::Image));
        assert_eq!(
            classify(false, true, Some("https://example.com/chat.png")),
            Some(ItemKind::Image)
        );
    }

    #[test]
    fn text_wins_over_an_image_rendering() {
        assert_eq!(
            classify(false, true, Some("Total 42")),
            Some(ItemKind::Text)
        );
        assert_eq!(
            classify(false, true, Some("voir https://example.com")),
            Some(ItemKind::Text)
        );
        assert_eq!(classify(false, false, Some("x")), Some(ItemKind::Text));
    }

    #[test]
    fn nothing_to_capture_without_any_representation() {
        assert_eq!(classify(false, false, None), None);
        assert_eq!(classify(false, false, Some("")), None);
    }

    #[test]
    fn binaries_up_to_50_megabytes_are_kept() {
        assert!(keeps_binary(0));
        assert!(keeps_binary(50_000_000));
        assert!(!keeps_binary(50_000_001));
        assert!(!keeps_binary(2_000_000_000));
    }

    #[test]
    fn a_large_image_gets_a_small_png_thumbnail_with_its_original_size() {
        let thumb = thumbnail(&encoded(1_000, 500, ImageFormat::Png)).unwrap();
        assert_eq!((thumb.width, thumb.height), (1_000, 500));
        let small = image::load_from_memory(&thumb.png).unwrap();
        assert_eq!((small.width(), small.height()), (128, 64));
        assert!(thumb.png.starts_with(b"\x89PNG"));
    }

    #[test]
    fn a_small_tiff_keeps_its_size() {
        let thumb = thumbnail(&encoded(40, 30, ImageFormat::Tiff)).unwrap();
        assert_eq!((thumb.width, thumb.height), (40, 30));
        let small = image::load_from_memory(&thumb.png).unwrap();
        assert_eq!((small.width(), small.height()), (40, 30));
    }

    #[test]
    fn undecodable_bytes_have_no_thumbnail() {
        assert_eq!(thumbnail(b"pas une image"), None);
        assert_eq!(thumbnail(&[]), None);
    }
}
