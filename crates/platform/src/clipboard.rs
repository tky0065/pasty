//! Lecture du presse-papiers général de macOS et de l'app au premier plan (App source).

use objc2::{AllocAnyThread, rc::Retained};
use objc2_app_kit::{NSImage, NSPasteboard, NSRunningApplication, NSWorkspace};
use objc2_foundation::{NSData, NSSize, NSString};

use pasty_core::{
    CONCEALED_MARKER, KEPT_REPRESENTATIONS, PLAIN_TEXT, Representation, is_sensitive_marker,
};

use crate::focus::is_other_app;

/// Type uniforme du texte brut dans le presse-papiers (`NSPasteboardTypeString`).
const PLAIN_TEXT_TYPE: &str = PLAIN_TEXT;

/// Au-delà de cette taille (50 Mo), les Représentations enrichies d'une copie sont
/// abandonnées : le texte brut seul est gardé.
pub const MAX_EXTRA_BYTES: usize = 50 * 1024 * 1024;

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

/// Un texte qui vient d'être copié, avec l'app au premier plan à ce moment-là.
pub struct Copied {
    /// La Représentation texte brut.
    pub text: String,
    /// Les autres Représentations gardées ([`KEPT_REPRESENTATIONS`] : RTF, HTML, URL).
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
        let icon = self.running.icon()?;
        // Une icône d'app contient une image par taille (16 à 1 024 px) : ne garder que
        // la plus petite qui atteint la taille visée, pour une base légère.
        let reps = icon.representations();
        let best = reps
            .iter()
            .filter(|rep| rep.pixelsWide() >= ICON_PIXELS)
            .min_by_key(|rep| rep.pixelsWide())
            .or_else(|| reps.iter().max_by_key(|rep| rep.pixelsWide()))?;
        let side = ICON_PIXELS as f64 / 2.;
        let small = NSImage::initWithSize(NSImage::alloc(), NSSize::new(side, side));
        small.addRepresentation(&best);
        small.TIFFRepresentation().map(|data| data.to_vec())
    }
}

/// Surveille le presse-papiers général. À interroger régulièrement : macOS ne prévient
/// pas des copies.
pub struct ClipboardWatcher {
    pasteboard: Retained<NSPasteboard>,
    tracker: ChangeTracker,
}

impl ClipboardWatcher {
    pub fn new() -> ClipboardWatcher {
        let pasteboard = NSPasteboard::generalPasteboard();
        let tracker = ChangeTracker::new(pasteboard.changeCount());
        ClipboardWatcher {
            pasteboard,
            tracker,
        }
    }

    /// Le texte copié depuis le dernier appel, s'il y en a un, avec ses Représentations
    /// enrichies. Une copie sans texte brut (image seule, fichier…) est ignorée pour
    /// l'instant.
    pub fn poll(&mut self) -> Option<Copied> {
        if !self.tracker.changed(self.pasteboard.changeCount()) {
            return None;
        }
        let text = self
            .pasteboard
            .stringForType(&NSString::from_str(PLAIN_TEXT_TYPE))?
            .to_string();
        let types: Vec<String> = self
            .pasteboard
            .types()
            .map(|types| types.iter().map(|kind| kind.to_string()).collect())
            .unwrap_or_default();
        let representations = kept_representations(&types, |uti| {
            self.pasteboard
                .dataForType(&NSString::from_str(uti))
                .map(|data| data.to_vec())
        });
        Some(Copied {
            text,
            representations,
            app: FrontApp::frontmost(),
            sensitive: is_sensitive_marker(&types),
        })
    }

    /// Remplace le contenu du presse-papiers par `text` et les autres Représentations
    /// `representations` (aucune pour Coller sans mise en forme), sans que ce
    /// changement soit ensuite signalé comme une copie. `concealed` le marque
    /// confidentiel, comme l'avait fait l'app source d'un Élément sensible, pour que les
    /// autres gestionnaires de presse-papiers le traitent de même. Renvoie `false` si
    /// macOS l'a refusé.
    pub fn write(
        &mut self,
        text: &str,
        representations: &[Representation],
        concealed: bool,
    ) -> bool {
        self.pasteboard.clearContents();
        // Le marqueur d'abord : un secret ne doit jamais se retrouver dans le
        // presse-papiers sans lui.
        let marked = !concealed
            || self.pasteboard.setString_forType(
                &NSString::from_str(""),
                &NSString::from_str(CONCEALED_MARKER),
            );
        // Les Représentations enrichies d'abord : une app qui lit la première qu'elle
        // connaît prend la mise en forme plutôt que le texte brut.
        let enriched = marked
            && representations.iter().all(|rep| {
                self.pasteboard.setData_forType(
                    Some(&NSData::with_bytes(&rep.data)),
                    &NSString::from_str(&rep.uti),
                )
            });
        let written = enriched
            && self.pasteboard.setString_forType(
                &NSString::from_str(text),
                &NSString::from_str(PLAIN_TEXT_TYPE),
            );
        self.tracker.sync(self.pasteboard.changeCount());
        written
    }
}

impl Default for ClipboardWatcher {
    fn default() -> Self {
        Self::new()
    }
}

/// Les Représentations à garder parmi les types `types` d'une copie, lues par `read`,
/// dans l'ordre du presse-papiers. Au-delà de [`MAX_EXTRA_BYTES`], aucune.
fn kept_representations(
    types: &[String],
    mut read: impl FnMut(&str) -> Option<Vec<u8>>,
) -> Vec<Representation> {
    let mut total = 0usize;
    let mut kept = Vec::new();
    for uti in types {
        if !KEPT_REPRESENTATIONS.contains(&uti.as_str())
            || kept.iter().any(|r: &Representation| r.uti == *uti)
        {
            continue;
        }
        let Some(data) = read(uti) else { continue };
        total = total.saturating_add(data.len());
        if total > MAX_EXTRA_BYTES {
            return Vec::new();
        }
        kept.push(Representation::new(uti.clone(), data));
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(
            kept_representations(&types, |uti| (uti == "public.html").then(|| vec![
                0;
                MAX_EXTRA_BYTES
                    + 1
            ]))
            .is_empty()
        );
        let kept = kept_representations(&types, |uti| (uti == "public.html").then(Vec::new));
        assert_eq!(kept.len(), 1);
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
