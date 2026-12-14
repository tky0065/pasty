//! Icône et menu de pasty dans la barre des menus.

use std::sync::Arc;

use anyhow::{Context, Result};
use futures::channel::mpsc::UnboundedSender;
use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{Menu, MenuEvent, MenuItem},
};

use crate::PlatformEvent;

/// Côté de l'icône en pixels (18 pt en Retina).
pub const ICON_SIZE: u32 = 36;

/// Libellés traduits du menu de la barre des menus.
pub struct MenuLabels {
    pub open: String,
    pub quit: String,
}

/// Icône de pasty dans la barre des menus ; disparaît quand elle est libérée.
pub struct MenuBar {
    _tray: TrayIcon,
}

impl MenuBar {
    /// Installe l'icône et son menu ; chaque choix devient un [`PlatformEvent`].
    pub fn install(labels: &MenuLabels, events: UnboundedSender<PlatformEvent>) -> Result<MenuBar> {
        let open = MenuItem::new(&labels.open, true, None);
        let quit = MenuItem::new(&labels.quit, true, None);
        let menu = Menu::new();
        menu.append(&open)?;
        menu.append(&quit)?;
        let icon = Icon::from_rgba(icon_rgba(ICON_SIZE), ICON_SIZE, ICON_SIZE)?;
        let tray = TrayIconBuilder::new()
            .with_icon_templated(icon)
            .with_tooltip("pasty")
            .with_menu(Box::new(menu))
            .build()
            .context("création de l'icône de barre des menus")?;
        let (open_id, quit_id) = (open.id().clone(), quit.id().clone());
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            let mapped = if event.id == open_id {
                Some(PlatformEvent::TogglePanel)
            } else if event.id == quit_id {
                Some(PlatformEvent::Quit)
            } else {
                None
            };
            if let Some(e) = mapped {
                let _ = events.unbounded_send(e);
            }
        })));
        Ok(MenuBar { _tray: tray })
    }
}

/// Dessine l'icône provisoire (un presse-papiers) en RGBA noir sur transparent.
///
/// macOS l'utilise comme image « template » : elle s'adapte aux modes clair et sombre.
pub fn icon_rgba(size: u32) -> Vec<u8> {
    let s = size as f32;
    // Planchette : rectangle aux coins arrondis, contour seul.
    let (bx0, by0, bx1, by1) = (s * 0.22, s * 0.17, s * 0.78, s * 0.92);
    let (radius, stroke) = (s * 0.09, s * 0.085);
    // Pince : petit rectangle plein en haut.
    let (cx0, cy0, cx1, cy1) = (s * 0.36, s * 0.08, s * 0.64, s * 0.26);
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
            if board || clip {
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

    #[test]
    fn icon_has_one_rgba_pixel_per_point() {
        let rgba = icon_rgba(ICON_SIZE);
        assert_eq!(rgba.len(), (ICON_SIZE * ICON_SIZE * 4) as usize);
    }

    #[test]
    fn icon_corners_are_transparent_and_outline_is_opaque() {
        let rgba = icon_rgba(ICON_SIZE);
        let alpha = |x: u32, y: u32| rgba[((y * ICON_SIZE + x) * 4 + 3) as usize];
        assert_eq!(alpha(0, 0), 0);
        assert_eq!(alpha(ICON_SIZE - 1, ICON_SIZE - 1), 0);
        let opaque = rgba.chunks(4).filter(|p| p[3] == 255).count();
        assert!(opaque > 20, "l'icône doit avoir un contour visible");
    }
}
