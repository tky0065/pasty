//! Icône et menu de pasty dans la barre des menus.

use std::sync::Arc;

use anyhow::{Context, Result};
use futures::channel::mpsc::UnboundedSender;
use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, accelerator::Accelerator},
};

use crate::{PlatformEvent, Shortcut};

/// Côté de l'icône en pixels (18 pt en Retina).
pub const ICON_SIZE: u32 = 36;

/// Libellés traduits du menu de la barre des menus.
pub struct MenuLabels {
    pub open: String,
    pub pause: String,
    pub resume: String,
    pub clear_history: String,
    pub settings: String,
    pub quit: String,
    /// Info-bulle de l'icône pendant une Pause de capture.
    pub paused_tooltip: String,
}

impl MenuLabels {
    /// Libellé du choix qui met en pause ou reprend la Capture.
    pub fn capture_toggle(&self, paused: bool) -> &str {
        if paused { &self.resume } else { &self.pause }
    }

    /// Info-bulle de l'icône.
    pub fn tooltip(&self, paused: bool) -> &str {
        if paused {
            &self.paused_tooltip
        } else {
            "pasty"
        }
    }
}

/// Icône de pasty dans la barre des menus ; disparaît quand elle est libérée.
pub struct MenuBar {
    tray: TrayIcon,
    open: MenuItem,
    capture_toggle: MenuItem,
    labels: MenuLabels,
}

impl MenuBar {
    /// Installe l'icône et son menu ; chaque choix devient un [`PlatformEvent`].
    /// `shortcut`, le raccourci global réellement enregistré, est affiché à droite de
    /// « Ouvrir pasty » ; rien n'y figure s'il n'a pas pu l'être.
    pub fn install(
        labels: MenuLabels,
        shortcut: Option<Shortcut>,
        events: UnboundedSender<PlatformEvent>,
    ) -> Result<MenuBar> {
        let key = |spec: &str| spec.parse::<Accelerator>().ok();
        let open = MenuItem::new(
            &labels.open,
            true,
            shortcut.and_then(Shortcut::to_menu_accelerator),
        );
        let capture_toggle = MenuItem::new(labels.capture_toggle(false), true, None);
        let clear = MenuItem::new(&labels.clear_history, true, None);
        let settings = MenuItem::new(&labels.settings, true, key("super+Comma"));
        let quit = MenuItem::new(&labels.quit, true, key("super+KeyQ"));
        let menu = Menu::new();
        menu.append(&open)?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&capture_toggle)?;
        menu.append(&clear)?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&settings)?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&quit)?;
        let tray = TrayIconBuilder::new()
            .with_icon_templated(menu_bar_icon(false)?)
            .with_tooltip(labels.tooltip(false))
            .with_menu(Box::new(menu))
            .build()
            .context("création de l'icône de barre des menus")?;
        let choices = [
            (open.id().clone(), PlatformEvent::TogglePanel),
            (
                capture_toggle.id().clone(),
                PlatformEvent::ToggleCapturePause,
            ),
            (clear.id().clone(), PlatformEvent::ClearHistory),
            (settings.id().clone(), PlatformEvent::OpenSettings),
            (quit.id().clone(), PlatformEvent::Quit),
        ];
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            if let Some((_, e)) = choices.iter().find(|(id, _)| *id == event.id) {
                let _ = events.unbounded_send(*e);
            }
        })));
        Ok(MenuBar {
            tray,
            open,
            capture_toggle,
            labels,
        })
    }

    /// Affiche à droite de « Ouvrir pasty » le raccourci global en vigueur, ou aucun.
    pub fn show_shortcut(&self, shortcut: Option<Shortcut>) {
        if let Err(error) = self
            .open
            .set_accelerator(shortcut.and_then(Shortcut::to_menu_accelerator))
        {
            eprintln!("pasty : raccourci du menu inchangé : {error}");
        }
    }

    /// Montre la Pause de capture : icône, info-bulle et libellé du choix.
    pub fn show_paused(&self, paused: bool) {
        self.capture_toggle
            .set_text(self.labels.capture_toggle(paused));
        match menu_bar_icon(paused) {
            Ok(icon) => {
                if let Err(error) = self.tray.set_icon_templated(Some(icon)) {
                    eprintln!("pasty : icône de barre des menus inchangée : {error:#}");
                }
            }
            Err(error) => eprintln!("pasty : icône de barre des menus inchangée : {error:#}"),
        }
        let _ = self.tray.set_tooltip(Some(self.labels.tooltip(paused)));
    }
}

fn menu_bar_icon(paused: bool) -> Result<Icon> {
    Icon::from_rgba(icon_rgba(ICON_SIZE, paused), ICON_SIZE, ICON_SIZE)
        .context("icône de barre des menus")
}

/// Dessine l'icône (un presse-papiers) en RGBA noir sur transparent ; pendant une
/// Pause de capture, deux barres de pause occupent la planchette.
///
/// macOS l'utilise comme image « template » : elle s'adapte aux modes clair et sombre.
pub fn icon_rgba(size: u32, paused: bool) -> Vec<u8> {
    let s = size as f32;
    // Planchette : rectangle aux coins arrondis, contour seul.
    let (bx0, by0, bx1, by1) = (s * 0.22, s * 0.17, s * 0.78, s * 0.92);
    let (radius, stroke) = (s * 0.09, s * 0.085);
    // Pince : petit rectangle plein en haut.
    let (cx0, cy0, cx1, cy1) = (s * 0.36, s * 0.08, s * 0.64, s * 0.26);
    // Barres de pause, centrées dans la planchette sous la pince.
    let (py0, py1) = (s * 0.40, s * 0.76);
    let bars = [(s * 0.37, s * 0.46), (s * 0.54, s * 0.63)];
    let inside = |x: f32, y: f32, x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
        let dx = (x0 + r - x).max(x - (x1 - r)).max(0.0);
        let dy = (y0 + r - y).max(y - (y1 - r)).max(0.0);
        x >= x0 && x <= x1 && y >= y0 && y <= y1 && dx * dx + dy * dy <= r * r
    };
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    for py in 0..size {
        for px in 0..size {
            let (x, y) = (px as f32 + 0.5, py as f32 + 0.5);
            let board = inside(x, y, bx0, by0, bx1, by1, radius)
                && !inside(
                    x,
                    y,
                    bx0 + stroke,
                    by0 + stroke,
                    bx1 - stroke,
                    by1 - stroke,
                    (radius - stroke).max(0.0),
                );
            let clip = inside(x, y, cx0, cy0, cx1, cy1, s * 0.03);
            let bar = paused
                && bars
                    .iter()
                    .any(|&(x0, x1)| inside(x, y, x0, py0, x1, py1, s * 0.02));
            if board || clip || bar {
                let i = ((py * size + px) * 4) as usize;
                rgba[i + 3] = 255;
            }
        }
    }
    rgba
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alpha(rgba: &[u8], x: u32, y: u32) -> u8 {
        rgba[((y * ICON_SIZE + x) * 4 + 3) as usize]
    }

    fn labels() -> MenuLabels {
        MenuLabels {
            open: "Ouvrir pasty".into(),
            pause: "Mettre en pause la capture".into(),
            resume: "Reprendre la capture".into(),
            clear_history: "Effacer l'historique…".into(),
            settings: "Réglages…".into(),
            quit: "Quitter pasty".into(),
            paused_tooltip: "pasty : capture en pause".into(),
        }
    }

    #[test]
    fn icon_has_one_rgba_pixel_per_point() {
        for paused in [false, true] {
            let rgba = icon_rgba(ICON_SIZE, paused);
            assert_eq!(rgba.len(), (ICON_SIZE * ICON_SIZE * 4) as usize);
        }
    }

    #[test]
    fn icon_corners_are_transparent_and_outline_is_opaque() {
        let rgba = icon_rgba(ICON_SIZE, false);
        assert_eq!(alpha(&rgba, 0, 0), 0);
        assert_eq!(alpha(&rgba, ICON_SIZE - 1, ICON_SIZE - 1), 0);
        let opaque = rgba.chunks(4).filter(|p| p[3] == 255).count();
        assert!(opaque > 20, "l'icône doit avoir un contour visible");
    }

    #[test]
    fn paused_icon_shows_two_bars_inside_the_board() {
        let (normal, paused) = (icon_rgba(ICON_SIZE, false), icon_rgba(ICON_SIZE, true));
        let y = ICON_SIZE * 58 / 100;
        // Au milieu de chaque barre : vide d'ordinaire, plein en pause.
        for x in [ICON_SIZE * 41 / 100, ICON_SIZE * 58 / 100] {
            assert_eq!(alpha(&normal, x, y), 0);
            assert_eq!(alpha(&paused, x, y), 255);
        }
        // Entre les deux barres, la planchette reste vide.
        assert_eq!(alpha(&paused, ICON_SIZE / 2, y), 0);
        // Le contour ne change pas.
        let outline = |rgba: &[u8]| {
            (0..ICON_SIZE)
                .map(|y| alpha(rgba, 9, y))
                .collect::<Vec<_>>()
        };
        assert_eq!(outline(&normal), outline(&paused));
    }

    #[test]
    fn capture_toggle_reads_pause_then_resume() {
        let labels = labels();
        assert_eq!(labels.capture_toggle(false), "Mettre en pause la capture");
        assert_eq!(labels.capture_toggle(true), "Reprendre la capture");
        assert_eq!(labels.tooltip(false), "pasty");
        assert_eq!(labels.tooltip(true), "pasty : capture en pause");
    }

    #[test]
    fn menu_shortcuts_parse() {
        assert!("super+Comma".parse::<Accelerator>().is_ok());
        assert!("super+KeyQ".parse::<Accelerator>().is_ok());
    }
}
