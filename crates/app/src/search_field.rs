//! Champ de recherche du Panneau : une ligne de texte, focalisée à l'ouverture.
//!
//! GPUI ne fournit pas de champ de saisie : celui-ci reprend l'exemple `input` de GPUI,
//! réduit à ce que la recherche demande (saisie, méthodes de saisie et accents morts,
//! effacement, curseur, tout sélectionner, coller). Chaque modification émet
//! [`QueryChanged`]. Les touches ↑ ↓ ⏎ Échap et ⌘ restent au Panneau.

use std::ops::Range;

use gpui::{
    App, Bounds, Context, CursorStyle, ElementId, ElementInputHandler, Entity, EntityInputHandler,
    EventEmitter, FocusHandle, GlobalElementId, KeyBinding, LayoutId, PaintQuad, Pixels,
    ShapedLine, SharedString, Style, TextRun, UTF16Selection, UnderlineStyle, Window, actions, div,
    fill, point, prelude::*, px, relative, size,
};

use crate::theme::Theme;

actions!(
    search_field,
    [
        Backspace,
        Delete,
        Left,
        Right,
        SelectLeft,
        SelectRight,
        SelectAll,
        Home,
        End,
        PasteText
    ]
);

/// Contexte des raccourcis du champ.
const KEY_CONTEXT: &str = "SearchField";

/// Longueur maximale d'une requête, en caractères : au-delà, la saisie est ignorée
/// (le surlignage est recalculé pour chaque ligne affichée).
const MAX_CHARS: usize = 200;

/// Hauteur du champ et taille du texte, en points.
const FIELD_HEIGHT: f32 = 28.;
const TEXT_SIZE: f32 = 13.;
const CARET_WIDTH: f32 = 1.;

/// Le texte du champ a changé.
pub struct QueryChanged;

pub struct SearchField {
    focus: FocusHandle,
    content: String,
    placeholder: SharedString,
    /// Sélection, en octets ; vide, c'est le curseur.
    selected: Range<usize>,
    reversed: bool,
    /// Texte en cours de composition (méthode de saisie, accent mort).
    marked: Option<Range<usize>>,
    last_layout: Option<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
}

impl EventEmitter<QueryChanged> for SearchField {}

impl SearchField {
    /// Enregistre les raccourcis du champ ; à appeler une fois au lancement.
    pub fn bind_keys(cx: &mut App) {
        let context = Some(KEY_CONTEXT);
        cx.bind_keys([
            KeyBinding::new("backspace", Backspace, context),
            KeyBinding::new("delete", Delete, context),
            KeyBinding::new("left", Left, context),
            KeyBinding::new("right", Right, context),
            KeyBinding::new("shift-left", SelectLeft, context),
            KeyBinding::new("shift-right", SelectRight, context),
            KeyBinding::new("cmd-a", SelectAll, context),
            KeyBinding::new("home", Home, context),
            KeyBinding::new("end", End, context),
            KeyBinding::new("cmd-left", Home, context),
            KeyBinding::new("cmd-right", End, context),
            KeyBinding::new("cmd-v", PasteText, context),
        ]);
    }

    pub fn new(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> SearchField {
        SearchField {
            focus: cx.focus_handle(),
            content: String::new(),
            placeholder: placeholder.into(),
            selected: 0..0,
            reversed: false,
            marked: None,
            last_layout: None,
            last_bounds: None,
        }
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    /// Remplace tout le texte du champ, curseur à la fin.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        let end = self.splice(0..self.content.len(), text, false, cx);
        self.selected = end..end;
        self.reversed = false;
        self.marked = None;
    }

    fn cursor(&self) -> usize {
        if self.reversed {
            self.selected.start
        } else {
            self.selected.end
        }
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.selected = offset..offset;
        self.reversed = false;
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        if self.reversed {
            self.selected.start = offset;
        } else {
            self.selected.end = offset;
        }
        if self.selected.end < self.selected.start {
            self.reversed = !self.reversed;
            self.selected = self.selected.end..self.selected.start;
        }
        cx.notify();
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content[..offset]
            .char_indices()
            .next_back()
            .map_or(0, |(index, _)| index)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content[offset..]
            .chars()
            .next()
            .map_or(self.content.len(), |c| offset + c.len_utf8())
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            self.select_to(self.previous_boundary(self.cursor()), cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            self.select_to(self.next_boundary(self.cursor()), cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        let target = if self.selected.is_empty() {
            self.previous_boundary(self.cursor())
        } else {
            self.selected.start
        };
        self.move_to(target, cx);
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        let target = if self.selected.is_empty() {
            self.next_boundary(self.cursor())
        } else {
            self.selected.end
        };
        self.move_to(target, cx);
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor()), cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor()), cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.selected = 0..self.content.len();
        self.reversed = false;
        cx.notify();
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, cx);
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.content.len(), cx);
    }

    fn paste_text(&mut self, _: &PasteText, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.replace_text_in_range(None, &text, window, cx);
        }
    }

    /// Remplace `range` (octets) par `text` réduit à une ligne et à la place restante,
    /// place le curseur après, et signale le changement, sauf pendant une composition
    /// (accent mort, méthode de saisie) : la requête ne compte qu'une fois validée.
    fn splice(
        &mut self,
        range: Range<usize>,
        text: &str,
        composing: bool,
        cx: &mut Context<Self>,
    ) -> usize {
        let kept = self.content.chars().count() - self.content[range.clone()].chars().count();
        let text: String = single_line(text)
            .chars()
            .take(MAX_CHARS.saturating_sub(kept))
            .collect();
        self.content.replace_range(range.clone(), &text);
        let end = range.start + text.len();
        if !composing {
            cx.emit(QueryChanged);
        }
        cx.notify();
        end
    }

    fn to_utf8(&self, offset: usize) -> usize {
        utf16_to_utf8(&self.content, offset)
    }

    fn to_utf16(&self, offset: usize) -> usize {
        self.content[..offset.min(self.content.len())]
            .encode_utf16()
            .count()
    }

    fn range_to_utf8(&self, range: &Range<usize>) -> Range<usize> {
        self.to_utf8(range.start)..self.to_utf8(range.end)
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.to_utf16(range.start)..self.to_utf16(range.end)
    }
}

/// Une requête tient sur une ligne : retours à la ligne et tabulations deviennent des
/// espaces, les autres caractères de contrôle disparaissent.
fn single_line(text: &str) -> String {
    text.chars()
        .filter_map(|c| match c {
            '\n' | '\r' | '\t' => Some(' '),
            c if c.is_control() => None,
            c => Some(c),
        })
        .collect()
}

/// Offset en octets du `offset`-ième code UTF-16 de `text` (borné à sa longueur).
fn utf16_to_utf8(text: &str, offset: usize) -> usize {
    let mut utf16 = 0;
    for (index, c) in text.char_indices() {
        if utf16 >= offset {
            return index;
        }
        utf16 += c.len_utf16();
    }
    text.len()
}

impl EntityInputHandler for SearchField {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_to_utf8(&range);
        actual.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected),
            reversed: self.reversed,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        // La composition est validée telle quelle : la requête change maintenant.
        if self.marked.take().is_some() {
            cx.emit(QueryChanged);
        }
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range
            .map(|range| self.range_to_utf8(&range))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone());
        let end = self.splice(range, text, false, cx);
        self.selected = end..end;
        self.reversed = false;
        self.marked = None;
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        new_selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range
            .map(|range| self.range_to_utf8(&range))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone());
        let start = range.start;
        let end = self.splice(range, text, !text.is_empty(), cx);
        self.marked = (end > start).then_some(start..end);
        let inserted = &self.content[start..end];
        let inserted_utf16 = inserted.encode_utf16().count();
        self.selected = match new_selected {
            Some(selected) => {
                start + utf16_to_utf8(inserted, selected.start.min(inserted_utf16))
                    ..start + utf16_to_utf8(inserted, selected.end.min(inserted_utf16))
            }
            None => end..end,
        };
        self.reversed = false;
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let Some(layout) = self.last_layout.as_ref() else {
            // Champ vide : la méthode de saisie s'ouvre au début du champ.
            return Some(Bounds::new(bounds.origin, size(px(0.), bounds.size.height)));
        };
        let range = self.range_to_utf8(&range);
        Some(Bounds::from_corners(
            point(
                bounds.left() + layout.x_for_index(range.start),
                bounds.top(),
            ),
            point(
                bounds.left() + layout.x_for_index(range.end),
                bounds.bottom(),
            ),
        ))
    }

    fn character_index_for_point(
        &mut self,
        position: gpui::Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let local = self.last_bounds?.localize(&position)?;
        let layout = self.last_layout.as_ref()?;
        Some(self.to_utf16(layout.closest_index_for_x(local.x)))
    }
}

impl Render for SearchField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::for_appearance(window.appearance());
        let focused = self.focus.is_focused(window);
        div()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::paste_text))
            .w_full()
            .h(px(FIELD_HEIGHT))
            .px(px(8.))
            .flex()
            .items_center()
            .rounded(px(6.))
            .overflow_hidden()
            .bg(theme.key)
            .border_1()
            // Le focus se lit à un filet d'encre atténuée, jamais au surligneur.
            .border_color(if focused { theme.ink_muted } else { theme.key })
            .text_size(px(TEXT_SIZE))
            .line_height(px(20.))
            .child(FieldText {
                field: cx.entity(),
                theme,
            })
    }
}

/// Ligne de texte du champ : la dessine avec curseur et sélection, et reçoit la saisie.
struct FieldText {
    field: Entity<SearchField>,
    theme: Theme,
}

struct FieldPaint {
    line: Option<ShapedLine>,
    caret: Option<PaintQuad>,
    selection: Option<PaintQuad>,
}

impl Element for FieldText {
    type RequestLayoutState = ();
    type PrepaintState = FieldPaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> FieldPaint {
        let field = self.field.read(cx);
        let style = window.text_style();
        let (text, color): (SharedString, _) = if field.content.is_empty() {
            (field.placeholder.clone(), self.theme.ink_muted)
        } else {
            (field.content.clone().into(), self.theme.ink)
        };
        let run = TextRun {
            len: text.len(),
            font: style.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        // Le texte en composition est souligné, comme partout sur macOS.
        let runs = match field.marked.as_ref() {
            Some(marked) if !field.content.is_empty() => [
                (0..marked.start, None),
                (
                    marked.clone(),
                    Some(UnderlineStyle {
                        color: Some(color),
                        thickness: px(1.),
                        wavy: false,
                    }),
                ),
                (marked.end..text.len(), None),
            ]
            .into_iter()
            .filter(|(range, _)| !range.is_empty())
            .map(|(range, underline)| TextRun {
                len: range.len(),
                underline,
                ..run.clone()
            })
            .collect(),
            _ => vec![run],
        };
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(text, font_size, &runs, None);
        let (cursor, selected) = if field.content.is_empty() {
            (0, 0..0)
        } else {
            (field.cursor(), field.selected.clone())
        };
        let (selection, caret) = if selected.is_empty() {
            let x = bounds.left() + line.x_for_index(cursor);
            let caret = fill(
                Bounds::new(
                    point(x, bounds.top()),
                    size(px(CARET_WIDTH), bounds.size.height),
                ),
                self.theme.ink,
            );
            (None, Some(caret))
        } else {
            let selection = fill(
                Bounds::from_corners(
                    point(
                        bounds.left() + line.x_for_index(selected.start),
                        bounds.top(),
                    ),
                    point(
                        bounds.left() + line.x_for_index(selected.end),
                        bounds.bottom(),
                    ),
                ),
                self.theme.thumb,
            );
            (Some(selection), None)
        };
        FieldPaint {
            line: Some(line),
            caret,
            selection,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        paint: &mut FieldPaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.field.read(cx).focus.clone();
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.field.clone()),
            cx,
        );
        if let Some(selection) = paint.selection.take() {
            window.paint_quad(selection);
        }
        let Some(line) = paint.line.take() else {
            return;
        };
        if let Err(error) = line.paint(
            bounds.origin,
            window.line_height(),
            gpui::TextAlign::Left,
            None,
            window,
            cx,
        ) {
            eprintln!("pasty : champ de recherche non dessiné : {error:#}");
        }
        if focus.is_focused(window)
            && let Some(caret) = paint.caret.take()
        {
            window.paint_quad(caret);
        }
        let has_content = !self.field.read(cx).content.is_empty();
        self.field.update(cx, |field, _| {
            // Le placeholder ne sert pas à placer le curseur de la méthode de saisie.
            field.last_layout = has_content.then_some(line);
            field.last_bounds = Some(bounds);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_query_stays_on_one_line() {
        assert_eq!(single_line("a\nb\tc\r"), "a b c ");
        assert_eq!(single_line("x\u{7}y"), "xy");
        assert_eq!(single_line("été"), "été");
    }

    #[test]
    fn utf16_offsets_map_to_byte_offsets() {
        assert_eq!(utf16_to_utf8("été", 0), 0);
        assert_eq!(utf16_to_utf8("été", 1), 2);
        assert_eq!(utf16_to_utf8("été", 3), 5);
        assert_eq!(utf16_to_utf8("a🙂b", 3), 5);
        assert_eq!(utf16_to_utf8("ab", 99), 2);
    }
}
