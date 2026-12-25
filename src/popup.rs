use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::Duration;

use anyhow::Result;
use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Galley, Id, Pos2, Rect, ScrollArea, Sense, Spinner,
    Stroke, UiBuilder, Vec2, pos2, scroll_area::ScrollBarVisibility, vec2,
};

use crate::{arabic, clipboard, theme};

// Sizes are in points.
pub const WIDTH: f32 = 480.0;
const MAX_HEIGHT: f32 = 360.0;
/// With less room than this next to the selection, the card covers part of the selection.
const MIN_HEIGHT: f32 = 160.0;
/// Space between the card and the toolbar, the selection and the screen edge.
const GAP: f32 = 8.0;
pub const PADDING: f32 = 16.0;
/// Height of the line with the spinner.
const LOADING_HEIGHT: f32 = 28.0;
const BUTTON_HEIGHT: f32 = 30.0;
const BUTTON_GAP: f32 = 8.0;
/// How far the card moves while it appears.
const SLIDE: f32 = 10.0;
/// The round number of a bubble, on the bubble and in its row.
const NUMBER_RADIUS: f32 = 11.0;
/// Space above and below the text of a row.
const ROW_PADDING: f32 = 6.0;
/// Space in a row for the number, to the right of the text.
const NUMBER_WIDTH: f32 = 2.0 * NUMBER_RADIUS + 18.0;
const COPIED_ICON: &str = "\u{e182}";
/// How long a copy button shows its result.
const COPIED_SECONDS: f64 = 1.5;

/// The card with the translation. Dropping it also drops the receiver, so the result of a
/// request that is still running is ignored. The work on a bubble also stops.
pub struct Popup {
    updates: Receiver<Update>,
    kind: Kind,
    state: State,
    /// The text before translation, once OCR has finished. A bubble has none, because the text
    /// that the model reads is not exact.
    original: Option<String>,
    copied: Option<Copied>,
    /// When the card appeared, and when its text did.
    since: Option<f64>,
    text_since: f64,
    /// The thread of a bubble sees when this is gone.
    _open: Arc<()>,
}

/// What a card translates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// Text that OCR has read.
    Text,
    /// The image itself.
    Bubble,
}

/// The last thing that was clicked to copy it.
struct Copied {
    source: CopySource,
    is_ok: bool,
    time: f64,
}

#[derive(Clone, Copy, PartialEq)]
enum CopySource {
    /// The button with this label.
    Button(&'static str),
    /// The row of the bubble with this index.
    Row(usize),
}

/// Several bubbles in one selection.
pub struct Group {
    /// Where each bubble is, in reading order. The selection goes from (0, 0) to (1, 1).
    pub places: Vec<Rect>,
    pub translate: TranslateGroup,
}

/// Gives its first argument the index of each bubble with its translation. The second one tells
/// whether the card still exists.
pub type TranslateGroup = Box<dyn FnOnce(&dyn Fn(usize, String), &dyn Fn() -> bool) -> Result<()>>;

/// One bubble of a group on the card.
#[derive(Default)]
struct Row {
    /// Empty when the bubble has no text.
    translation: Option<String>,
    /// Filled the first time the row is drawn with its translation.
    text: Option<arabic::Paragraph>,
}

enum Update {
    Original(String),
    /// The first translation, and whether a check follows.
    Translation(String, Check),
    /// A better translation, or `None` to keep the one on the card.
    Checked(Option<String>),
    /// The selection has several bubbles, at these places.
    Group(Vec<Rect>),
    /// The translation of one of them.
    Row(usize, String),
    Error(String),
}

enum State {
    Reading,
    Translating,
    Done {
        translation: String,
        /// Filled the first time the card is drawn.
        text: Option<arabic::Paragraph>,
        check: Check,
    },
    Group {
        places: Vec<Rect>,
        rows: Vec<Row>,
    },
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Check {
    /// There is no check, or it changed nothing.
    None,
    Running,
    Corrected,
}

impl Popup {
    /// Runs `read_text` and then `translate` in a background thread.
    pub fn start(
        ctx: &egui::Context,
        read_text: impl FnOnce() -> Result<String> + Send + 'static,
        translate: impl FnOnce(&str) -> Result<String> + Send + 'static,
    ) -> Self {
        Self::spawn(ctx, Kind::Text, State::Reading, move |send, _| {
            let result = read_text().and_then(|text| {
                if text.is_empty() {
                    return Ok(Update::Error("No text found".to_owned()));
                }
                send(Update::Original(text.clone()));
                translate(&text).map(|text| Update::Translation(text, Check::None))
            });
            send(result.unwrap_or_else(|error| Update::Error(format!("{error:#}"))));
        })
    }

    /// Runs `find_group` in a background thread, and then the translation of that group. If there is
    /// none, it runs `translate` and then `correct`. `correct` receives the first
    /// translation and returns a better one, if any. Both can ask whether the card still exists.
    /// Without `correct` the first translation stays.
    pub fn start_bubble(
        ctx: &egui::Context,
        find_group: impl FnOnce() -> Option<Group> + Send + 'static,
        translate: impl FnOnce(&dyn Fn() -> bool) -> Result<String> + Send + 'static,
        correct: Option<
            impl FnOnce(&str, &dyn Fn() -> bool) -> Result<Option<String>> + Send + 'static,
        >,
    ) -> Self {
        Self::spawn(ctx, Kind::Bubble, State::Translating, |send, is_open| {
            if let Some(group) = find_group() {
                send(Update::Group(group.places));
                let show = |index, text| send(Update::Row(index, text));
                if let Err(error) = (group.translate)(&show, is_open) {
                    send(Update::Error(format!("{error:#}")));
                }
                return;
            }
            let first = match translate(is_open) {
                Ok(text) if text.is_empty() => {
                    return send(Update::Error("No text found".to_owned()));
                }
                Ok(text) => text,
                Err(error) => return send(Update::Error(format!("{error:#}"))),
            };
            let Some(correct) = correct else {
                return send(Update::Translation(first, Check::None));
            };
            send(Update::Translation(first.clone(), Check::Running));
            // The first translation is still good when the check fails, so the card shows no
            // error.
            send(Update::Checked(correct(&first, is_open).unwrap_or(None)));
        })
    }

    /// Runs `work` in a background thread. It gets a function that sends an update to the card,
    /// and one that tells whether the card still exists.
    fn spawn(
        ctx: &egui::Context,
        kind: Kind,
        state: State,
        work: impl FnOnce(&dyn Fn(Update), &dyn Fn() -> bool) + Send + 'static,
    ) -> Self {
        let (sender, updates) = mpsc::channel();
        let ctx = ctx.clone();
        let open = Arc::new(());
        let card = Arc::downgrade(&open);
        thread::spawn(move || {
            // Sending fails when the card is gone. The result is not needed then.
            let send = |update| {
                let _ = sender.send(update);
                ctx.request_repaint();
            };
            work(&send, &|| card.strong_count() > 0);
        });
        Self {
            updates,
            kind,
            state,
            original: None,
            copied: None,
            since: None,
            text_since: 0.0,
            _open: open,
        }
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    #[cfg(test)]
    pub fn finished_original(&mut self) -> Option<String> {
        self.receive();
        self.original.clone()
    }

    pub fn has_failed(&self) -> bool {
        matches!(self.state, State::Failed(_))
    }

    /// Draws the card, with the translation in `text_size`. Returns its place and whether Close was clicked.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        text_size: f32,
        selection: Rect,
        toolbar: Rect,
        screen: Rect,
        glass: Option<theme::Glass>,
    ) -> (Rect, bool) {
        self.receive();

        let now = ui.input(|input| input.time);
        let since = *self.since.get_or_insert(now);
        let appeared = theme::progress(ui.ctx(), since);
        let ui = &mut ui.new_child(UiBuilder::new().max_rect(screen));
        ui.multiply_opacity(appeared);
        let painter = ui.painter().clone();
        let text_width = WIDTH - 2.0 * PADDING;
        if let State::Group { places, .. } = &self.state {
            draw_places(ui, places, selection);
        }
        let copied_row = match &self.copied {
            Some(copied) if now - copied.time < COPIED_SECONDS => match copied.source {
                CopySource::Row(index) => Some((index, copied.is_ok)),
                CopySource::Button(_) => None,
            },
            _ => None,
        };
        let mut is_new = false;
        let body = match &mut self.state {
            State::Reading => Body::Loading("Reading text…"),
            State::Translating => Body::Loading("Translating…"),
            State::Done {
                translation, text, ..
            } => {
                is_new = text.is_none();
                if is_new {
                    self.text_since = now;
                }
                Body::Arabic(text.get_or_insert_with(|| {
                    arabic::layout(&painter, translation, text_size, text_width)
                }))
            }
            State::Group { rows, .. } => {
                for row in rows.iter_mut() {
                    if let (Some(translation), None) = (&row.translation, &row.text) {
                        let width = text_width - NUMBER_WIDTH;
                        row.text = Some(arabic::layout(&painter, translation, text_size, width));
                    }
                }
                Body::Rows(rows, copied_row)
            }
            State::Failed(message) => Body::Error(painter.layout(
                message.clone(),
                FontId::proportional(15.0),
                theme::ERROR,
                text_width,
            )),
        };

        let height = (body.height() + 3.0 * PADDING + BUTTON_HEIGHT).min(MAX_HEIGHT);
        let id = Id::unique("card height").with(since.to_bits());
        let moving_height = theme::glide(ui.ctx(), id, height);
        let card = card_rect(selection, toolbar, screen, moving_height)
            .translate(vec2(0.0, (1.0 - appeared) * SLIDE));
        theme::floating_surface(&painter, card, glass, theme::accent(ui));

        let inside = card.shrink(PADDING);
        let buttons_top = inside.bottom() - BUTTON_HEIGHT;
        let body_rect = Rect::from_min_max(inside.min, pos2(inside.right(), buttons_top - PADDING));
        let text_appeared = theme::progress(ui.ctx(), self.text_since);
        let is_moving = moving_height != height;
        let clicked = body.draw(ui, body_rect, is_new, text_appeared, is_moving);
        if let (Some(index), State::Group { rows, .. }) = (clicked, &self.state)
            && let Some(text) = &rows[index].translation
        {
            self.copied = Some(copy(ui, CopySource::Row(index), text));
        }
        let close = self.draw_buttons(ui, inside, buttons_top);
        (card, close)
    }

    fn receive(&mut self) {
        loop {
            match self.updates.try_recv() {
                Ok(Update::Original(text)) => {
                    self.original = Some(text);
                    self.state = State::Translating;
                }
                Ok(Update::Translation(translation, check)) => {
                    self.state = State::Done {
                        translation,
                        text: None,
                        check,
                    };
                }
                Ok(Update::Checked(Some(translation))) => {
                    self.state = State::Done {
                        translation,
                        text: None,
                        check: Check::Corrected,
                    };
                    // "Copied" was about the old text.
                    self.copied = None;
                }
                Ok(Update::Checked(None)) => self.end_check(),
                Ok(Update::Group(places)) => {
                    let rows = places.iter().map(|_| Row::default()).collect();
                    self.state = State::Group { places, rows };
                }
                Ok(Update::Row(index, translation)) => {
                    if let State::Group { rows, .. } = &mut self.state
                        && let Some(row) = rows.get_mut(index)
                    {
                        row.translation = Some(translation);
                    }
                }
                Ok(Update::Error(message)) => self.state = State::Failed(message),
                Err(TryRecvError::Disconnected)
                    if matches!(self.state, State::Reading | State::Translating)
                        || self.has_unfinished_rows() =>
                {
                    self.state = State::Failed("the translation stopped unexpectedly".to_owned());
                }
                Err(TryRecvError::Disconnected) => {
                    self.end_check();
                    return;
                }
                Err(TryRecvError::Empty) => return,
            }
        }
    }

    /// Whether this is a group with a bubble that has no result yet.
    fn has_unfinished_rows(&self) -> bool {
        matches!(&self.state, State::Group { rows, .. }
            if rows.iter().any(|row| row.translation.is_none()))
    }

    /// Removes "Checking…", if it is there.
    fn end_check(&mut self) {
        if let State::Done { check, .. } = &mut self.state
            && *check == Check::Running
        {
            *check = Check::None;
        }
    }

    /// Returns whether Close was clicked.
    fn draw_buttons(&mut self, ui: &egui::Ui, inside: Rect, top: f32) -> bool {
        let now = ui.input(|input| input.time);
        let (first, note) = match &self.state {
            State::Done {
                translation, check, ..
            } => {
                let note = match check {
                    Check::None => None,
                    Check::Running => Some(("Checking…", theme::MUTED)),
                    Check::Corrected => Some(("Corrected", theme::SUCCESS)),
                };
                (("Copy translation", 124.0, Some(translation.clone())), note)
            }
            State::Group { rows, .. } => {
                let text = all_rows(rows);
                let note = text.is_none().then_some(("Translating…", theme::MUTED));
                (("Copy all", 78.0, text), note)
            }
            _ => (("Copy translation", 124.0, None), None),
        };
        let original = ("Copy original", 106.0, self.original.clone());
        let buttons = [Some(first), (self.kind == Kind::Text).then_some(original)];

        let mut left = inside.left();
        for (label, width, text) in buttons.into_iter().flatten() {
            let rect = Rect::from_min_size(pos2(left, top), vec2(width, BUTTON_HEIGHT));
            left += width + BUTTON_GAP;
            let source = CopySource::Button(label);
            let shown = match &self.copied {
                Some(copied) if copied.source == source && now - copied.time < COPIED_SECONDS => {
                    if copied.is_ok {
                        "Copied"
                    } else {
                        "Copy failed"
                    }
                }
                _ => label,
            };
            if button(ui, rect, label, shown, text.is_some())
                && let Some(text) = text
            {
                self.copied = Some(copy(ui, source, &text));
            }
        }
        if let Some((text, color)) = note {
            ui.painter().text(
                pos2(left + 4.0, top + BUTTON_HEIGHT / 2.0),
                Align2::LEFT_CENTER,
                text,
                FontId::proportional(13.0),
                color,
            );
        }
        let close = Rect::from_min_max(
            pos2(inside.right() - 64.0, top),
            pos2(inside.right(), top + BUTTON_HEIGHT),
        );
        button(ui, close, "Close", "Close", true)
    }
}

/// Every translation of a group in order, one on each line, once the last one is there.
fn all_rows(rows: &[Row]) -> Option<String> {
    let texts: Option<Vec<&str>> = rows.iter().map(|row| row.translation.as_deref()).collect();
    let texts: Vec<&str> = texts?.into_iter().filter(|text| !text.is_empty()).collect();
    (!texts.is_empty()).then(|| texts.join("\n"))
}

fn copy(ui: &egui::Ui, source: CopySource, text: &str) -> Copied {
    // Draws again when the result must disappear.
    ui.ctx()
        .request_repaint_after(Duration::from_secs_f64(COPIED_SECONDS));
    Copied {
        source,
        is_ok: clipboard::copy(text).is_ok(),
        time: ui.input(|input| input.time),
    }
}

/// Draws the number of each bubble at the top left of its text.
fn draw_places(ui: &egui::Ui, places: &[Rect], selection: Rect) {
    for (index, place) in places.iter().enumerate() {
        let corner = selection.min + place.min.to_vec2() * selection.size();
        // The number must not cover the start of the text, nor leave the selection.
        let center = corner
            .max(selection.min + Vec2::splat(NUMBER_RADIUS))
            .min(selection.max - Vec2::splat(NUMBER_RADIUS));
        draw_number(ui, center, index);
    }
}

fn draw_number(ui: &egui::Ui, center: Pos2, index: usize) {
    let text = (index + 1).to_string();
    draw_circle(
        ui,
        center,
        &text,
        theme::bold(12.0),
        theme::accent(ui),
        theme::on_accent(ui),
    );
}

fn draw_circle(
    ui: &egui::Ui,
    center: Pos2,
    text: &str,
    font: FontId,
    fill: Color32,
    text_color: Color32,
) {
    let painter = ui.painter();
    let border = Stroke::new(1.5, theme::BACKGROUND);
    painter.circle(center, NUMBER_RADIUS, fill, border);
    painter.text(center, Align2::CENTER_CENTER, text, font, text_color);
}

/// What the card shows above its buttons.
enum Body<'a> {
    Loading(&'a str),
    Arabic(&'a arabic::Paragraph),
    /// The bubbles of a group, and the row that was just copied with whether that worked.
    Rows(&'a [Row], Option<(usize, bool)>),
    Error(Arc<Galley>),
}

impl Row {
    fn height(&self) -> f32 {
        let text = self.text.as_ref().map_or(0.0, arabic::Paragraph::height);
        text.max(2.0 * NUMBER_RADIUS) + 2.0 * ROW_PADDING
    }

    /// Returns whether the row was clicked. `copied` tells whether the text was just copied, or
    /// could not be.
    fn draw(&self, ui: &egui::Ui, rect: Rect, index: usize, copied: Option<bool>) -> bool {
        let has_text = self
            .translation
            .as_ref()
            .is_some_and(|text| !text.is_empty());
        let mut clicked = false;
        if has_text {
            let response = ui
                .interact(rect, Id::unique("bubble row").with(index), Sense::CLICK)
                .on_hover_cursor(CursorIcon::PointingHand);
            theme::button(ui, rect, &response, theme::ButtonKind::Flat);
            clicked = response.clicked();
        }

        let first_line = rect.top() + ROW_PADDING + NUMBER_RADIUS;
        let center = pos2(rect.right() - ROW_PADDING - NUMBER_RADIUS, first_line);
        match copied {
            Some(true) => draw_circle(
                ui,
                center,
                COPIED_ICON,
                theme::icon(14.0),
                theme::SUCCESS,
                theme::text_on(theme::SUCCESS),
            ),
            Some(false) => draw_circle(
                ui,
                center,
                "!",
                theme::bold(12.0),
                theme::ERROR,
                theme::text_on(theme::ERROR),
            ),
            None => draw_number(ui, center, index),
        }

        let text_right = rect.right() - NUMBER_WIDTH;
        match &self.text {
            Some(text) if has_text => {
                let top = rect.center().y - text.height() / 2.0;
                text.draw(ui.painter(), pos2(text_right, top), theme::TEXT);
            }
            _ => {
                let text = match self.translation {
                    Some(_) => "No text found",
                    None => "…",
                };
                ui.painter().text(
                    pos2(text_right, first_line),
                    Align2::RIGHT_CENTER,
                    text,
                    FontId::proportional(14.0),
                    theme::MUTED,
                );
            }
        }
        clicked
    }
}

impl Body<'_> {
    fn height(&self) -> f32 {
        match self {
            Body::Loading(_) => LOADING_HEIGHT,
            Body::Arabic(text) => text.height(),
            Body::Rows(rows, _) => rows.iter().map(Row::height).sum(),
            Body::Error(text) => text.rect.height(),
        }
    }

    /// Returns the index of the row that was clicked, if any.
    fn draw(
        &self,
        ui: &mut egui::Ui,
        rect: Rect,
        scroll_to_top: bool,
        opacity: f32,
        is_moving: bool,
    ) -> Option<usize> {
        if let Body::Loading(label) = self {
            let spinner =
                Rect::from_center_size(pos2(rect.left() + 10.0, rect.center().y), vec2(18.0, 18.0));
            Spinner::new()
                .color(theme::accent(ui))
                .paint_at(ui, spinner);
            ui.painter().text(
                pos2(rect.left() + 30.0, rect.center().y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(15.0),
                theme::TEXT,
            );
            return None;
        }

        // Wider than the text, so that the scroll bar is in the padding and not on the text.
        let area_rect = rect.with_max_x(rect.right() + PADDING - 4.0);
        ui.scope_builder(UiBuilder::new().max_rect(area_rect), |ui| {
            ui.multiply_opacity(opacity);
            let mut area = ScrollArea::vertical()
                .id_salt("translation")
                .auto_shrink(false);
            if is_moving {
                // The text only seems too long, because the card is still growing.
                area = area.scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden);
            }
            if scroll_to_top {
                area = area.vertical_scroll_offset(0.0);
            }
            area.show(ui, |ui| {
                let size = vec2(rect.width(), self.height());
                let (content, _) = ui.allocate_exact_size(size, Sense::hover());
                self.draw_content(ui, content)
            })
            .inner
        })
        .inner
    }

    fn draw_content(&self, ui: &egui::Ui, content: Rect) -> Option<usize> {
        match self {
            Body::Loading(_) => None,
            Body::Error(text) => {
                ui.painter().galley(content.min, text.clone(), theme::ERROR);
                None
            }
            Body::Arabic(text) => {
                text.draw(ui.painter(), content.right_top(), theme::TEXT);
                None
            }
            Body::Rows(rows, copied) => {
                let mut clicked = None;
                let mut top = content.top();
                for (index, row) in rows.iter().enumerate() {
                    let size = vec2(content.width(), row.height());
                    let rect = Rect::from_min_size(pos2(content.left(), top), size);
                    top = rect.bottom();
                    let copied = copied
                        .filter(|(copied, _)| *copied == index)
                        .map(|(_, is_ok)| is_ok);
                    if row.draw(ui, rect, index, copied) {
                        clicked = Some(index);
                    }
                }
                clicked
            }
        }
    }
}

/// Draws a text button and returns whether it was clicked.
fn button(ui: &egui::Ui, rect: Rect, id: &str, label: &str, enabled: bool) -> bool {
    // Not focusable, like the toolbar buttons, so that Enter has only one meaning.
    let sense = if enabled {
        Sense::CLICK
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, Id::unique(id), sense);
    let foreground = if enabled {
        theme::button(ui, rect, &response, theme::ButtonKind::Normal)
    } else {
        theme::DISABLED
    };
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(14.0),
        foreground,
    );
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand).clicked()
    } else {
        false
    }
}

/// Places a card that needs `height`: below the toolbar and the selection, or else above them,
/// or else on the side with more room, or else on the selection itself.
///
/// The side depends on the largest height, so the card does not jump when the result arrives.
fn card_rect(selection: Rect, toolbar: Rect, screen: Rect, height: f32) -> Rect {
    let height = height.min(MAX_HEIGHT);
    let used = selection.union(toolbar);
    let below = used.bottom() + GAP;
    let above = used.top() - GAP;
    let room_below = screen.bottom() - GAP - below;
    let room_above = above - GAP - screen.top();

    let (is_below, edge, room) = if room_below >= MAX_HEIGHT {
        (true, below, room_below)
    } else if room_above >= MAX_HEIGHT {
        (false, above, room_above)
    } else if room_below.max(room_above) >= MIN_HEIGHT {
        if room_below >= room_above {
            (true, below, room_below)
        } else {
            (false, above, room_above)
        }
    } else if toolbar.center().y < screen.center().y {
        let edge = toolbar.bottom() + GAP;
        (true, edge, screen.bottom() - GAP - edge)
    } else {
        let edge = toolbar.top() - GAP;
        (false, edge, edge - GAP - screen.top())
    };

    let height = height.min(room);
    let top = if is_below { edge } else { edge - height };
    let left = (toolbar.right() - WIDTH).max(screen.left() + GAP);
    Rect::from_min_size(pos2(left, top), vec2(WIDTH, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(2048.0, 1152.0));

    /// The card for a selection from `top` to `bottom` and a toolbar that starts at `toolbar`.
    fn card_for(top: f32, bottom: f32, toolbar: f32, height: f32) -> Rect {
        let selection = Rect::from_min_max(pos2(500.0, top), pos2(1100.0, bottom));
        let toolbar = Rect::from_min_size(pos2(923.0, toolbar), vec2(177.0, 48.0));
        let card = card_rect(selection, toolbar, SCREEN, height);
        assert!(SCREEN.contains_rect(card), "{card:?}");
        assert!(!card.intersects(toolbar), "{card:?}");
        card
    }

    #[test]
    fn card_is_below_the_toolbar() {
        let card = card_for(100.0, 300.0, 308.0, 200.0);
        assert_eq!(card.right_top(), pos2(1100.0, 364.0));
        assert_eq!(card.height(), 200.0);
    }

    #[test]
    fn card_is_above_when_there_is_no_room_below() {
        let toolbar_below = card_for(600.0, 900.0, 908.0, 200.0);
        assert_eq!(toolbar_below.bottom(), 592.0);
        let toolbar_above = card_for(600.0, 1140.0, 544.0, 200.0);
        assert_eq!(toolbar_above.bottom(), 536.0);
    }

    #[test]
    fn long_text_stops_at_the_maximum_height() {
        assert_eq!(card_for(100.0, 300.0, 308.0, 5000.0).height(), MAX_HEIGHT);
    }

    #[test]
    fn card_shrinks_when_neither_side_has_full_room() {
        let card = card_for(300.0, 900.0, 908.0, 5000.0);
        assert_eq!((card.top(), card.bottom()), (8.0, 292.0));
    }

    #[test]
    fn card_covers_a_selection_as_tall_as_the_screen() {
        assert_eq!(card_for(0.0, 1152.0, 1096.0, 200.0).bottom(), 1088.0);
        assert_eq!(card_for(60.0, 1152.0, 4.0, 200.0).top(), 60.0);
    }

    #[test]
    fn card_stays_on_screen_at_the_left() {
        let selection = Rect::from_min_max(pos2(0.0, 100.0), pos2(20.0, 120.0));
        let toolbar = Rect::from_min_size(pos2(8.0, 128.0), vec2(177.0, 48.0));
        assert_eq!(card_rect(selection, toolbar, SCREEN, 200.0).left(), 8.0);
    }

    fn finished(
        read_text: impl FnOnce() -> Result<String> + Send + 'static,
        translate: impl FnOnce(&str) -> Result<String> + Send + 'static,
    ) -> Popup {
        wait(Popup::start(
            &egui::Context::default(),
            read_text,
            translate,
        ))
    }

    /// Waits until the thread of `popup` has nothing more to send.
    fn wait(mut popup: Popup) -> Popup {
        while popup.has_unfinished_rows()
            || matches!(
                popup.state,
                State::Reading
                    | State::Translating
                    | State::Done {
                        check: Check::Running,
                        ..
                    }
            )
        {
            thread::sleep(Duration::from_millis(1));
            popup.receive();
        }
        popup
    }

    /// The text on the card of a bubble once the check has ended, and the result of the check.
    fn checked(
        correct: impl FnOnce(&str, &dyn Fn() -> bool) -> Result<Option<String>> + Send + 'static,
    ) -> (String, Check) {
        let ctx = egui::Context::default();
        let popup = wait(Popup::start_bubble(
            &ctx,
            || None,
            |_| Ok("first".into()),
            Some(correct),
        ));
        assert_eq!(popup.original, None);
        match popup.state {
            State::Done {
                translation, check, ..
            } => (translation, check),
            _ => panic!("the first translation is gone"),
        }
    }

    #[test]
    fn better_translation_replaces_the_first() {
        assert_eq!(
            checked(|first, _| Ok(Some(format!("not {first}")))),
            ("not first".to_owned(), Check::Corrected)
        );
    }

    #[test]
    fn first_translation_stays_when_the_check_changes_nothing() {
        let unchanged = ("first".to_owned(), Check::None);
        assert_eq!(checked(|_, _| Ok(None)), unchanged);
        assert_eq!(checked(|_, _| anyhow::bail!("no Ollama")), unchanged);
        assert_eq!(checked(|_, _| panic!("expected in this test")), unchanged);
    }

    #[test]
    fn first_translation_shows_during_the_check() {
        let (release, wait) = mpsc::channel::<()>();
        let mut popup = Popup::start_bubble(
            &egui::Context::default(),
            || None,
            |_| Ok("first".into()),
            Some(move |_: &str, _: &dyn Fn() -> bool| {
                let _ = wait.recv();
                Ok(None)
            }),
        );
        while matches!(popup.state, State::Translating) {
            thread::sleep(Duration::from_millis(1));
            popup.receive();
        }
        assert!(matches!(
            &popup.state,
            State::Done { translation, check: Check::Running, .. } if translation == "first"
        ));
        drop(release);
    }

    #[test]
    fn card_without_a_check_ends_with_the_first_translation() {
        let never = false.then_some(|_: &str, _: &dyn Fn() -> bool| Ok(None));
        let popup = Popup::start_bubble(
            &egui::Context::default(),
            || None,
            |_| Ok("first".into()),
            never,
        );
        let update = popup.updates.recv().unwrap();
        assert!(matches!(update, Update::Translation(text, Check::None) if text == "first"));
        assert!(popup.updates.recv().is_err(), "there is no second update");
    }

    #[test]
    fn closing_the_card_stops_the_check() {
        let (sender, seen) = mpsc::channel();
        let popup = Popup::start_bubble(
            &egui::Context::default(),
            || None,
            |_| Ok("first".into()),
            Some(move |_: &str, is_open: &dyn Fn() -> bool| {
                let _ = sender.send(is_open());
                while is_open() {
                    thread::sleep(Duration::from_millis(1));
                }
                let _ = sender.send(is_open());
                Ok(None)
            }),
        );
        let limit = Duration::from_secs(5);
        assert!(seen.recv_timeout(limit).unwrap());
        drop(popup);
        assert!(!seen.recv_timeout(limit).unwrap());
    }

    #[test]
    fn failed_bubble_is_an_error() {
        let ctx = egui::Context::default();
        let unused = |_: &str, _: &dyn Fn() -> bool| panic!("must not run");
        assert!(
            wait(Popup::start_bubble(
                &ctx,
                || None,
                |_| anyhow::bail!("no Ollama"),
                Some(unused)
            ))
            .has_failed()
        );
        assert!(
            wait(Popup::start_bubble(
                &ctx,
                || None,
                |_| Ok(String::new()),
                Some(unused)
            ))
            .has_failed()
        );
    }

    /// A card for `count` bubbles, once `translate` has ended.
    fn finished_group(
        count: usize,
        translate: impl FnOnce(&dyn Fn(usize, String), &dyn Fn() -> bool) -> Result<()> + Send + 'static,
    ) -> Popup {
        let unused = |_: &str, _: &dyn Fn() -> bool| panic!("must not run");
        wait(Popup::start_bubble(
            &egui::Context::default(),
            move || {
                Some(Group {
                    places: vec![Rect::ZERO; count],
                    translate: Box::new(translate),
                })
            },
            |_| panic!("must not run"),
            Some(unused),
        ))
    }

    #[test]
    fn group_has_one_row_for_each_bubble() {
        let popup = finished_group(3, |show, _| {
            for (index, text) in [(1, ""), (0, "أ"), (2, "ج")] {
                show(index, text.to_owned());
            }
            Ok(())
        });
        let State::Group { rows, .. } = &popup.state else {
            panic!("the rows are gone");
        };
        let texts: Vec<_> = rows.iter().map(|row| row.translation.as_deref()).collect();
        assert_eq!(texts, [Some("أ"), Some(""), Some("ج")]);
        assert_eq!(all_rows(rows).as_deref(), Some("أ\nج"));
    }

    #[test]
    fn copy_all_waits_for_every_bubble() {
        let row = |text: Option<&str>| Row {
            translation: text.map(str::to_owned),
            text: None,
        };
        assert_eq!(all_rows(&[row(Some("أ")), row(None)]), None);
        assert_eq!(all_rows(&[row(Some(""))]), None);
    }

    #[test]
    fn failed_group_is_an_error() {
        let failed = finished_group(2, |show, _| {
            show(0, "أ".to_owned());
            anyhow::bail!("no Ollama")
        });
        assert!(failed.has_failed());
        assert!(finished_group(2, |_, _| panic!("expected in this test")).has_failed());
    }

    #[test]
    fn shows_the_translation() {
        let popup = finished(|| Ok("Hello".into()), |text| Ok(format!("[{text}]")));
        assert!(matches!(popup.state, State::Done { translation, .. } if translation == "[Hello]"));
        assert_eq!(popup.original.as_deref(), Some("Hello"));
    }

    #[test]
    fn failed_translation_keeps_the_original() {
        let popup = finished(|| Ok("Hello".into()), |_| anyhow::bail!("no Ollama"));
        assert!(matches!(&popup.state, State::Failed(message) if message == "no Ollama"));
        assert_eq!(popup.original.as_deref(), Some("Hello"));
    }

    #[test]
    fn empty_text_is_not_translated() {
        let popup = finished(|| Ok(String::new()), |_| panic!("must not run"));
        assert!(matches!(popup.state, State::Failed(message) if message == "No text found"));
    }

    #[test]
    fn crashed_thread_is_an_error() {
        assert!(finished(|| panic!("expected in this test"), |_| Ok(String::new())).has_failed());
    }
}
