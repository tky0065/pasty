//! Lecture et écriture du presse-papiers général de macOS (texte, images, fichiers), et
//! app au premier plan (App source).

use std::path::{Path, PathBuf};

use objc2::{AllocAnyThread, rc::Retained, runtime::ProtocolObject};
use objc2_app_kit::{
    NSImage, NSPasteboard, NSPasteboardWriting, NSRunningApplication, NSWorkspace,
};
use objc2_foundation::{NSArray, NSData, NSSize, NSString, NSURL};
use pasty_core::{
    CONCEALED_MARKER, ItemKind, KEPT_REPRESENTATIONS, Representation, classify,
    is_sensitive_marker, keeps_binary,
};

use crate::focus::is_other_app;

/// Type uniforme du texte brut dans le presse-papiers (`NSPasteboardTypeString`).
const PLAIN_TEXT_TYPE: &str = "public.utf8-plain-text";

/// Type uniforme d'une référence de fichier (`NSPasteboardTypeFileURL`).
const FILE_URL_TYPE: &str = "public.file-url";

/// Types d'images lus, par ordre de préférence : le PNG est plus léger que le TIFF.
const IMAGE_TYPES: [&str; 2] = ["public.png", "public.tiff"];

/// Côté visé des icônes de fichiers, en pixels (64 pt en Retina dans l'aperçu).
pub const FILE_ICON_PIXELS: isize = 128;

/// Côté visé des icônes d'apps, en pixels (16 pt en Retina, avec de la marge).
pub const ICON_PIXELS: isize = 64;

/// Détecte les changements du presse-papiers par son compteur (`changeCount`), qui
/// augmente à chaque nouvelle copie, quelle que soit l'app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChangeTracker {
    last: isize,
}

impl ChangeTracker {
    /// Part du compteur actuel : ce qui est déjà dans le presse-papiers ne compte pas.
    pub fn new(current: isize) -> ChangeTracker {
        ChangeTracker { last: current }
    }

    /// Vrai une seule fois par nouvelle valeur du compteur.
    pub fn changed(&mut self, current: isize) -> bool {
        let changed = current != self.last;
        self.last = current;
        changed
    }

    /// Prend `current` comme déjà vu : un changement fait par pasty lui-même.
    pub fn sync(&mut self, current: isize) {
        self.last = current;
    }
}

/// Ce qui vient d'être copié, réduit au Type d'élément retenu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Clip {
    Text(String),
    /// Fichiers copiés (Finder) : leurs chemins seulement, jamais leur contenu.
    Files(Vec<PathBuf>),
    Image(CopiedImage),
}

/// Une image copiée, de 50 Mo au plus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopiedImage {
    pub bytes: Vec<u8>,
    /// Type uniforme lu (`public.png` ou `public.tiff`).
    pub uti: String,
    /// Texte copié avec l'image (son adresse), éventuellement vide.
    pub text: String,
}

/// Une copie, avec l'app au premier plan à ce moment-là.
pub struct Copied {
    pub clip: Clip,
    /// Pour un texte, ses autres Représentations gardées ([`KEPT_REPRESENTATIONS`] :
    /// RTF, HTML, URL) ; aucune pour une image ou des fichiers.
    pub representations: Vec<Representation>,
    pub app: Option<FrontApp>,
    /// Copie signalée confidentielle (`org.nspasteboard.ConcealedType`…) : à capturer
    /// comme Élément sensible.
    pub sensitive: bool,
}

/// Application au premier plan au moment d'une copie.
pub struct FrontApp {
    pub bundle_id: Option<String>,
    pub name: String,
    running: Retained<NSRunningApplication>,
}

impl FrontApp {
    /// L'application actuellement au premier plan, si macOS en signale une et si ce
    /// n'est pas pasty lui-même (une copie faite pendant que le Panneau est ouvert
    /// n'a pas d'App source connue).
    pub fn frontmost() -> Option<FrontApp> {
        let running = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        if !is_other_app(Some(running.processIdentifier()), std::process::id() as i32) {
            return None;
        }
        let bundle_id = running.bundleIdentifier().map(|id| id.to_string());
        let name = running
            .localizedName()
            .map(|name| name.to_string())
            .or_else(|| bundle_id.clone())?;
        Some(FrontApp {
            bundle_id,
            name,
            running,
        })
    }

    /// Icône de l'app, réduite à une seule image d'environ [`ICON_PIXELS`] de côté,
    /// au format TIFF (que GPUI sait afficher).
    pub fn icon_tiff(&self) -> Option<Vec<u8>> {
        small_tiff(&*self.running.icon()?, ICON_PIXELS)
    }
}

/// Icône Finder d'un fichier (ou l'icône générique s'il n'existe plus), réduite à
/// environ [`FILE_ICON_PIXELS`] de côté, au format TIFF.
pub fn file_icon_tiff(path: &Path) -> Option<Vec<u8>> {
    let path = NSString::from_str(&path.to_string_lossy());
    small_tiff(
        &NSWorkspace::sharedWorkspace().iconForFile(&path),
        FILE_ICON_PIXELS,
    )
}

/// Une icône contient une image par taille (16 à 1 024 px) : ne garder que la plus
/// petite qui atteint `pixels` de côté, pour une image légère.
fn small_tiff(icon: &NSImage, pixels: isize) -> Option<Vec<u8>> {
    let reps = icon.representations();
    let best = reps
        .iter()
        .filter(|rep| rep.pixelsWide() >= pixels)
        .min_by_key(|rep| rep.pixelsWide())
        .or_else(|| reps.iter().max_by_key(|rep| rep.pixelsWide()))?;
    let side = pixels as f64 / 2.;
    let small = NSImage::initWithSize(NSImage::alloc(), NSSize::new(side, side));
    small.addRepresentation(&best);
    small.TIFFRepresentation().map(|data| data.to_vec())
}

/// Surveille le presse-papiers général. À interroger régulièrement : macOS ne prévient
/// pas des copies.
pub struct ClipboardWatcher {
    pasteboard: Retained<NSPasteboard>,
    tracker: ChangeTracker,
}

impl ClipboardWatcher {
    pub fn new() -> ClipboardWatcher {
        Self::watching(NSPasteboard::generalPasteboard())
    }

    fn watching(pasteboard: Retained<NSPasteboard>) -> ClipboardWatcher {
        let tracker = ChangeTracker::new(pasteboard.changeCount());
        ClipboardWatcher {
            pasteboard,
            tracker,
        }
    }

    /// Ce qui a été copié depuis le dernier appel, s'il y a quelque chose à capturer.
    pub fn poll(&mut self) -> Option<Copied> {
        if !self.tracker.changed(self.pasteboard.changeCount()) {
            return None;
        }
        let types = self.types();
        let clip = self.read(&types)?;
        let representations = match clip {
            Clip::Text(_) => kept_representations(&types, |uti| {
                self.pasteboard
                    .dataForType(&NSString::from_str(uti))
                    .map(|data| data.to_vec())
            }),
            Clip::Files(_) | Clip::Image(_) => Vec::new(),
        };
        Some(Copied {
            clip,
            representations,
            app: FrontApp::frontmost(),
            sensitive: is_sensitive_marker(&types),
        })
    }

    /// Prend le contenu actuel comme déjà vu, sans le lire : pendant une Pause de
    /// capture, ce qui est copié ne doit pas être capturé à la reprise.
    pub fn skip(&mut self) {
        self.tracker.sync(self.pasteboard.changeCount());
    }

    /// Le contenu actuel, réduit au Type d'élément retenu par [`classify`]. Une image
    /// de plus de 50 Mo n'est pas gardée : il n'en reste que son texte.
    fn read(&self, types: &[String]) -> Option<Clip> {
        let has = |wanted: &str| types.iter().any(|t| t == wanted);
        let image_type = IMAGE_TYPES.into_iter().find(|t| has(t));
        let text = self
            .pasteboard
            .stringForType(&NSString::from_str(PLAIN_TEXT_TYPE))
            .map(|text| text.to_string());
        let as_text = |text: Option<String>| text.filter(|t| !t.is_empty()).map(Clip::Text);
        match classify(has(FILE_URL_TYPE), image_type.is_some(), text.as_deref())? {
            // `classify` ne distingue pas les sortes de texte : le Store s'en charge.
            ItemKind::Text | ItemKind::RichText | ItemKind::Link | ItemKind::Color => as_text(text),
            ItemKind::File => {
                let paths = self.file_paths();
                if paths.is_empty() {
                    as_text(text)
                } else {
                    Some(Clip::Files(paths))
                }
            }
            ItemKind::Image => {
                let uti = image_type?;
                let data = self.pasteboard.dataForType(&NSString::from_str(uti));
                match data {
                    Some(data) if keeps_binary(data.length() as u64) => {
                        Some(Clip::Image(CopiedImage {
                            bytes: data.to_vec(),
                            uti: uti.to_owned(),
                            text: text.unwrap_or_default(),
                        }))
                    }
                    Some(data) => {
                        eprintln!(
                            "pasty : image de {} octets, au-delà de 50 Mo : seul son texte est gardé",
                            data.length()
                        );
                        as_text(text)
                    }
                    None => as_text(text),
                }
            }
        }
    }

    /// Types uniformes présents dans le presse-papiers.
    fn types(&self) -> Vec<String> {
        self.pasteboard
            .types()
            .map(|types| types.iter().map(|t| t.to_string()).collect())
            .unwrap_or_default()
    }

    /// Chemins des fichiers copiés, un par élément du presse-papiers.
    fn file_paths(&self) -> Vec<PathBuf> {
        let file_url = NSString::from_str(FILE_URL_TYPE);
        let Some(items) = self.pasteboard.pasteboardItems() else {
            return Vec::new();
        };
        items
            .iter()
            .filter_map(|item| item.stringForType(&file_url))
            .filter_map(|url| NSURL::URLWithString(&url))
            .filter(|url| url.isFileURL())
            .filter_map(|url| url.path())
            .map(|path| PathBuf::from(path.to_string()))
            .collect()
    }

    /// Remplace le contenu du presse-papiers par `text`, sans que ce changement soit
    /// ensuite signalé comme une copie. Renvoie `false` si macOS l'a refusé.
    /// `concealed` le marque confidentiel, comme l'avait fait l'app source d'un Élément
    /// sensible, pour que les autres gestionnaires de presse-papiers le traitent de même.
    pub fn write_text(&mut self, text: &str, concealed: bool) -> bool {
        self.replace(concealed, |pasteboard| {
            pasteboard.setString_forType(
                &NSString::from_str(text),
                &NSString::from_str(PLAIN_TEXT_TYPE),
            )
        })
    }

    /// Remplace le contenu du presse-papiers par `text` et ses autres Représentations
    /// (RTF, HTML…), pour que l'app où l'on colle retrouve la mise en forme d'origine.
    /// Renvoie `false` si macOS a refusé le texte ; une Représentation refusée laisse
    /// coller au moins le texte brut.
    pub fn write_rich(
        &mut self,
        text: &str,
        representations: &[Representation],
        concealed: bool,
    ) -> bool {
        self.replace(concealed, |pasteboard| {
            // Le texte brut d'abord : une Représentation refusée ne doit pas laisser le
            // presse-papiers vide, on collera au moins le texte.
            let written = pasteboard.setString_forType(
                &NSString::from_str(text),
                &NSString::from_str(PLAIN_TEXT_TYPE),
            );
            for rep in representations {
                if !pasteboard.setData_forType(
                    Some(&NSData::with_bytes(&rep.data)),
                    &NSString::from_str(&rep.uti),
                ) {
                    eprintln!("pasty : Représentation {} refusée au collage", rep.uti);
                }
            }
            written
        })
    }

    /// Remplace le contenu du presse-papiers par ces fichiers, comme une copie dans le
    /// Finder. Renvoie `false` si macOS l'a refusé.
    pub fn write_files(&mut self, paths: &[PathBuf], concealed: bool) -> bool {
        let urls: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> = paths
            .iter()
            .map(|path| {
                let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
                ProtocolObject::from_retained(url)
            })
            .collect();
        let urls = NSArray::from_retained_slice(&urls);
        self.replace(concealed, |pasteboard| pasteboard.writeObjects(&urls))
    }

    /// Remplace le contenu du presse-papiers par une image de type `uti`, et son texte
    /// s'il n'est pas vide. Renvoie `false` si macOS l'a refusé.
    pub fn write_image(&mut self, bytes: &[u8], uti: &str, text: &str, concealed: bool) -> bool {
        self.replace(concealed, |pasteboard| {
            let data = NSData::with_bytes(bytes);
            let image = pasteboard.setData_forType(Some(&data), &NSString::from_str(uti));
            image
                && (text.is_empty()
                    || pasteboard.setString_forType(
                        &NSString::from_str(text),
                        &NSString::from_str(PLAIN_TEXT_TYPE),
                    ))
        })
    }

    /// Vide le presse-papiers, y écrit avec `write`, puis prend ce changement comme
    /// déjà vu : pasty ne capture pas ce qu'il remet lui-même. `concealed` pose d'abord
    /// le marqueur confidentiel : un secret ne doit jamais s'y trouver sans lui.
    fn replace(&mut self, concealed: bool, write: impl FnOnce(&NSPasteboard) -> bool) -> bool {
        self.pasteboard.clearContents();
        let marked = !concealed
            || self.pasteboard.setString_forType(
                &NSString::from_str(""),
                &NSString::from_str(CONCEALED_MARKER),
            );
        let written = marked && write(&self.pasteboard);
        self.tracker.sync(self.pasteboard.changeCount());
        written
    }
}

impl Default for ClipboardWatcher {
    fn default() -> Self {
        Self::new()
    }
}

/// Les Représentations à garder parmi les types `types` d'une copie de texte, lues par
/// `read`, dans l'ordre du presse-papiers. Au-delà de 50 Mo en tout, aucune : seul le
/// texte brut est gardé.
fn kept_representations(
    types: &[String],
    mut read: impl FnMut(&str) -> Option<Vec<u8>>,
) -> Vec<Representation> {
    let mut total = 0u64;
    let mut kept: Vec<Representation> = Vec::new();
    for uti in types {
        if !KEPT_REPRESENTATIONS.contains(&uti.as_str()) || kept.iter().any(|r| r.uti == *uti) {
            continue;
        }
        let Some(data) = read(uti) else { continue };
        total = total.saturating_add(data.len() as u64);
        if !keeps_binary(total) {
            eprintln!("pasty : mise en forme de plus de 50 Mo : seul le texte brut est gardé");
            return Vec::new();
        }
        kept.push(Representation::new(uti.clone(), data));
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use pasty_core::MAX_BINARY_BYTES;

    #[test]
    fn only_rich_text_and_link_representations_are_kept() {
        let types: Vec<String> = [
            "public.utf8-plain-text",
            "public.rtf",
            "com.apple.iWork.pasteboardState",
            "public.html",
            "public.rtf",
            "public.png",
            "public.url",
        ]
        .map(String::from)
        .to_vec();
        let kept = kept_representations(&types, |uti| Some(uti.as_bytes().to_vec()));
        let utis: Vec<&str> = kept.iter().map(|rep| rep.uti.as_str()).collect();
        assert_eq!(utis, ["public.rtf", "public.html", "public.url"]);
        assert_eq!(kept[0].data, b"public.rtf");
    }

    #[test]
    fn oversized_or_unreadable_representations_are_dropped() {
        let types = vec!["public.rtf".to_owned(), "public.html".to_owned()];
        let huge = MAX_BINARY_BYTES as usize + 1;
        assert!(
            kept_representations(&types, |uti| (uti == "public.html").then(|| vec![0; huge]))
                .is_empty()
        );
        let kept = kept_representations(&types, |uti| (uti == "public.html").then(Vec::new));
        assert_eq!(kept.len(), 1);
    }

    #[test]
    fn written_rich_text_reads_back_with_all_its_representations() {
        let mut board = Private::new();
        let reps = [
            Representation::new("public.rtf", br"{\rtf1 \b gras}".to_vec()),
            Representation::new("public.html", b"<b>gras</b>".to_vec()),
        ];
        assert!(board.0.write_rich("gras", &reps, true));
        assert!(board.0.poll().is_none());
        let types = board.0.types();
        assert!(types.iter().any(|t| t == CONCEALED_MARKER));
        assert_eq!(board.0.read(&types), Some(Clip::Text("gras".into())));
        let read = kept_representations(&types, |uti| {
            board
                .0
                .pasteboard
                .dataForType(&NSString::from_str(uti))
                .map(|data| data.to_vec())
        });
        assert_eq!(read, reps);
    }

    #[test]
    fn a_change_is_reported_once() {
        let mut tracker = ChangeTracker::new(5);
        assert!(!tracker.changed(5));
        assert!(tracker.changed(6));
        assert!(!tracker.changed(6));
        assert!(tracker.changed(9));
    }

    #[test]
    fn a_change_made_by_pasty_is_not_reported() {
        let mut tracker = ChangeTracker::new(5);
        tracker.sync(6);
        assert!(!tracker.changed(6));
        assert!(tracker.changed(7));
    }

    /// Presse-papiers privé, pour ne pas toucher à celui de l'utilisateur (`objc2` ne
    /// lie pas `releaseGlobally` : macOS l'oublie à la fin de la session).
    struct Private(ClipboardWatcher);

    impl Private {
        fn new() -> Private {
            Private(ClipboardWatcher::watching(
                NSPasteboard::pasteboardWithUniqueName(),
            ))
        }
    }

    #[test]
    fn written_text_reads_back_and_is_not_reported_as_a_copy() {
        let mut board = Private::new();
        assert!(board.0.write_text("Bonjour", false));
        assert!(board.0.poll().is_none());
        assert_eq!(
            board.0.read(&board.0.types()),
            Some(Clip::Text("Bonjour".into()))
        );
    }

    #[test]
    fn a_skipped_copy_is_never_reported() {
        let mut board = Private::new();
        board.0.pasteboard.clearContents();
        board.0.pasteboard.setString_forType(
            &NSString::from_str("en pause"),
            &NSString::from_str(PLAIN_TEXT_TYPE),
        );
        board.0.skip();
        assert!(board.0.poll().is_none());
        board.0.pasteboard.clearContents();
        board.0.pasteboard.setString_forType(
            &NSString::from_str("après"),
            &NSString::from_str(PLAIN_TEXT_TYPE),
        );
        assert_eq!(
            board.0.poll().map(|c| c.clip),
            Some(Clip::Text("après".into()))
        );
    }

    #[test]
    fn written_files_read_back_as_files() {
        let dir = std::env::temp_dir();
        // NSURL décompose les accents (NFD) des chemins inexistants : noms ASCII.
        let paths = vec![dir.join("pasty a.pdf"), dir.join("video (2).mov")];
        let mut board = Private::new();
        assert!(board.0.write_files(&paths, false));
        assert_eq!(board.0.read(&board.0.types()), Some(Clip::Files(paths)));
    }

    #[test]
    fn concealed_files_and_images_carry_the_marker() {
        let mut board = Private::new();
        let concealed = |board: &Private| board.0.types().iter().any(|t| t == CONCEALED_MARKER);
        let paths = vec![std::env::temp_dir().join("secret.pdf")];
        assert!(board.0.write_files(&paths, true));
        assert!(concealed(&board));
        assert_eq!(
            board.0.read(&board.0.types()),
            Some(Clip::Files(paths.clone()))
        );
        assert!(
            board
                .0
                .write_image(b"\x89PNG\r\n\x1a\n", "public.png", "", true)
        );
        assert!(concealed(&board));
        assert!(matches!(
            board.0.read(&board.0.types()),
            Some(Clip::Image(_))
        ));
        assert!(board.0.write_files(&paths, false));
        assert!(!concealed(&board));
    }

    #[test]
    fn a_written_image_reads_back_with_its_type_and_text() {
        let mut board = Private::new();
        let bytes = b"\x89PNG\r\n\x1a\nfaux".to_vec();
        assert!(board.0.write_image(&bytes, "public.png", "", false));
        assert_eq!(
            board.0.read(&board.0.types()),
            Some(Clip::Image(CopiedImage {
                bytes: bytes.clone(),
                uti: "public.png".into(),
                text: String::new(),
            }))
        );
        // Une image copiée d'un navigateur, avec son adresse.
        assert!(
            board
                .0
                .write_image(&bytes, "public.tiff", "https://a.fr/x.png", false)
        );
        let Some(Clip::Image(image)) = board.0.read(&board.0.types()) else {
            panic!("une image avec son adresse reste une image");
        };
        assert_eq!(image.uti, "public.tiff");
        assert_eq!(image.text, "https://a.fr/x.png");
        // Texte et rendu image (tableur) : c'est du texte.
        assert!(board.0.write_image(&bytes, "public.png", "Total 42", false));
        assert_eq!(
            board.0.read(&board.0.types()),
            Some(Clip::Text("Total 42".into()))
        );
    }

    #[test]
    fn an_empty_pasteboard_has_nothing_to_capture() {
        let mut board = Private::new();
        assert!(board.0.write_text("", false));
        assert_eq!(board.0.read(&board.0.types()), None);
    }

    #[test]
    fn a_file_icon_is_a_small_tiff() {
        let tiff = file_icon_tiff(Path::new("/Applications")).expect("icône");
        assert!(tiff.starts_with(b"MM\0*") || tiff.starts_with(b"II*\0"));
        assert!(
            tiff.len() < 300_000,
            "icône trop lourde : {} octets",
            tiff.len()
        );
        assert!(file_icon_tiff(Path::new("/pas/de/fichier.pdf")).is_some());
    }

    #[test]
    fn the_frontmost_app_icon_is_a_small_tiff() {
        // Il y a toujours une app au premier plan dans une session macOS ouverte.
        let Some(app) = FrontApp::frontmost() else {
            return;
        };
        assert!(!app.name.is_empty());
        let tiff = app.icon_tiff().expect("icône");
        assert!(tiff.starts_with(b"MM\0*") || tiff.starts_with(b"II*\0"));
        assert!(
            tiff.len() < 100_000,
            "icône trop lourde : {} octets",
            tiff.len()
        );
    }
}
