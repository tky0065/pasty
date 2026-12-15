//! Lecture du texte des images (OCR) avec le framework Vision de macOS. Tout se passe
//! sur la machine : Vision ne fait aucune requête réseau pour reconnaître du texte.

use anyhow::{Result, anyhow};
use objc2::{AllocAnyThread, rc::autoreleasepool};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSString};
use objc2_vision::{
    VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel,
};

/// Langues lues, par ordre de préférence : celles de l'interface de pasty.
const LANGUAGES: [&str; 2] = ["fr-FR", "en-US"];

/// Texte lu dans l'image `bytes` (PNG, TIFF, JPEG…), une ligne par bloc de texte
/// reconnu ; vide si l'image n'en contient pas. Bloque le temps de la lecture (de
/// quelques dizaines de millisecondes à quelques secondes) : à appeler hors du thread
/// principal.
pub fn recognize_text(bytes: &[u8]) -> Result<String> {
    autoreleasepool(|_| {
        let request = VNRecognizeTextRequest::new();
        request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
        request.setUsesLanguageCorrection(true);
        let languages: Vec<_> = LANGUAGES
            .iter()
            .map(|tag| NSString::from_str(tag))
            .collect();
        request.setRecognitionLanguages(&NSArray::from_retained_slice(&languages));

        let handler = VNImageRequestHandler::initWithData_options(
            VNImageRequestHandler::alloc(),
            &NSData::with_bytes(bytes),
            &NSDictionary::new(),
        );
        let requests: &VNRequest = &request;
        handler
            .performRequests_error(&NSArray::from_slice(&[requests]))
            .map_err(|error| anyhow!("lecture du texte de l'image : {error}"))?;

        let lines: Vec<String> = request
            .results()
            .map(|observations| observations.to_vec())
            .unwrap_or_default()
            .iter()
            .filter_map(|observation| observation.topCandidates(1).firstObject())
            .map(|candidate| candidate.string().to_string())
            .filter(|line| !line.trim().is_empty())
            .collect();
        Ok(lines.join("\n"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_of_an_image_is_read_on_the_machine() {
        let bytes = include_bytes!("../tests/fixtures/facture.png");
        let text = recognize_text(bytes).unwrap();
        assert!(text.contains("Facture"), "texte lu : {text:?}");
        assert!(text.contains("2026-118"), "texte lu : {text:?}");
        assert!(text.contains("Total"), "texte lu : {text:?}");
    }

    #[test]
    fn an_image_without_text_reads_as_empty() {
        let png = include_bytes!("../tests/fixtures/blank.png");
        assert_eq!(recognize_text(png).unwrap(), "");
    }

    #[test]
    fn bytes_that_are_not_an_image_are_an_error() {
        assert!(recognize_text(b"pas une image").is_err());
    }
}
