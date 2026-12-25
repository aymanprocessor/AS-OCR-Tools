use std::sync::Arc;

use anyhow::{Result, anyhow};
use eframe::egui::{
    self, Align2, Color32, ColorImage, CursorIcon, Event, Id, Key, Painter, Pos2, Rect, Sense,
    Shape, Stroke, TextureHandle, TextureId, TextureOptions, UiBuilder, Vec2, ViewportBuilder,
    ViewportCommand, pos2, vec2,
};
use xcap::image::{RgbaImage, imageops};

use crate::popup::{Group, Kind, Popup};
use crate::settings::Settings;
use crate::theme::{self, ButtonKind};

/// Shortest side of a selection, in image pixels.
const MIN_SIDE: u32 = 10;

// Sizes below are in points: physical pixels divided by the display scaling.
const HANDLE_RADIUS: f32 = 4.5;
/// Larger than the drawn handle, so that it is easy to grab.
const HANDLE_REACH: f32 = 10.0;
/// Space between the toolbar and the selection, and between the toolbar and the screen edge.
const TOOLBAR_GAP: f32 = 8.0;
const TOOLBAR_PADDING: f32 = 6.0;
const BUTTON_SIZE: f32 = 36.0;
const BUTTON_GAP: f32 = 4.0;
/// Width that the separator adds before the last button.
const SEPARATOR_WIDTH: f32 = 9.0;
const ICON_SIZE: f32 = 20.0;

/// The toolbar buttons: icon, tooltip and what they do.
const BUTTONS: [(&str, &str, Command); 5] = [
    (
        "\u{e16e}",
        "Translate bubbles (Enter)",
        Command::Translate(Kind::Bubble),
    ),
    (
        "\u{e4a2}",
        "Translate text (T)",
        Command::Translate(Kind::Text),
    ),
    (
        "\u{e1ca}",
        "Copy text (Ctrl+C)",
        Command::Finish(Action::CopyText),
    ),
    (
        "\u{e248}",
        "Save (Ctrl+S)",
        Command::Finish(Action::SavePng),
    ),
    ("\u{e4f6}", "Cancel (Esc)", Command::Cancel),
];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Command {
    /// Shows the translation on the selection. The window stays open.
    Translate(Kind),
    /// Closes the window and returns the action.
    Finish(Action),
    Cancel,
}

/// What to do with the selected area once the window has closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    CopyText,
    SavePng,
}

/// A rectangle in image pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

type Translate = Box<dyn Fn(&str) -> Result<String> + Send + Sync>;

type FindBubbles = Box<dyn Fn(Region) -> Result<Vec<Region>> + Send + Sync>;
type TranslateGroup =
    Box<dyn Fn(&[Region], &dyn Fn(usize, String), &dyn Fn() -> bool) -> Result<()> + Send + Sync>;
type TranslateBubble = Box<dyn Fn(Region, &dyn Fn() -> bool) -> Result<String> + Send + Sync>;
pub type CorrectBubble =
    Box<dyn Fn(Region, &str, &dyn Fn() -> bool) -> Result<Option<String>> + Send + Sync>;

/// The work behind the two translate buttons. It runs in a background thread.
///
/// The bubble functions also receive a function that tells whether the result is still needed.
pub struct Tasks {
    /// Returns the bubbles in a region, in reading order.
    pub find_bubbles: FindBubbles,
    /// Translates several bubbles. Gives its second argument the index and the translation of each.
    pub translate_group: TranslateGroup,
    pub translate_bubble: TranslateBubble,
    /// Receives the first translation, and returns a better one if it finds one. Without it the
    /// first translation is not checked.
    pub correct_bubble: Option<CorrectBubble>,
    pub read_text: Box<dyn Fn(Region) -> Result<String> + Send + Sync>,
    pub translate: Translate,
}

/// Shows `image`, a capture of the primary monitor, on that monitor and lets the user
/// select a rectangle on it, translate it there, or choose an action from a toolbar.
///
/// Returns `None` when the user closes the window without an action.
pub fn select_region(
    image: &RgbaImage,
    tasks: Tasks,
    settings: &Settings,
) -> Result<Option<(Action, Region)>> {
    let options = eframe::NativeOptions {
        // Fullscreen uses the monitor that holds the window. The primary one starts at (0, 0).
        viewport: ViewportBuilder::default()
            .with_position([0.0, 0.0])
            .with_decorations(false)
            .with_fullscreen(true),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    let mut outcome = None;
    let arabic_font = settings.load_font();
    eframe::run_native(
        "Select an area",
        options,
        Box::new(|creation| {
            let ctx = &creation.egui_ctx;
            // Without the font only Translate fails.
            let (font, font_error) = match arabic_font {
                Ok(font) => (Some(font), None),
                Err(error) => (None, Some(format!("{error:#}"))),
            };
            theme::apply(ctx, settings, font);
            Ok(Box::new(Selector {
                image,
                tasks: Arc::new(tasks),
                font_error,
                text_size: settings.text_size(),
                after_selecting: settings.after_selecting,
                texture: None,
                blurred: None,
                toolbar_since: None,
                region: None,
                drag: None,
                popup: None,
                card: None,
                outcome: &mut outcome,
            }))
        }),
    )
    .map_err(|error| anyhow!("the selection window failed: {error}"))?;
    Ok(outcome)
}

struct Selector<'a> {
    image: &'a RgbaImage,
    tasks: Arc<Tasks>,
    /// Why Arabic cannot be shown, if so.
    font_error: Option<String>,
    /// The font size of the translation.
    text_size: f32,
    /// The translation that starts by itself after a drag, if any.
    after_selecting: Option<Kind>,
    /// Loaded in the first frame: before it, egui does not know the largest size that the GPU
    /// accepts and refuses images wider than 2048 pixels.
    texture: Option<TextureHandle>,
    /// The same image, small and blurred, for the glass.
    blurred: Option<TextureHandle>,
    /// When the toolbar appeared, while there is one.
    toolbar_since: Option<f64>,
    region: Option<Region>,
    drag: Option<Drag>,
    popup: Option<Popup>,
    /// Where the popup was drawn in the last frame.
    card: Option<Rect>,
    outcome: &'a mut Option<(Action, Region)>,
}

/// What the left button is doing since it was pressed at `start`, in image pixels.
struct Drag {
    start: (u32, u32),
    /// The selection when the button was pressed.
    original: Option<Region>,
    kind: DragKind,
}

#[derive(Clone, Copy, PartialEq)]
enum DragKind {
    New,
    Move,
    Resize(Handle),
}

/// A round handle: -1 is the left or top edge, 1 the right or bottom edge, 0 the middle.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Handle {
    x: i32,
    y: i32,
}

const HANDLES: [Handle; 8] = [
    Handle { x: -1, y: -1 },
    Handle { x: 0, y: -1 },
    Handle { x: 1, y: -1 },
    Handle { x: 1, y: 0 },
    Handle { x: 1, y: 1 },
    Handle { x: 0, y: 1 },
    Handle { x: -1, y: 1 },
    Handle { x: -1, y: 0 },
];

impl eframe::App for Selector<'_> {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let screen = ctx.viewport_rect();

        self.handle_mouse(&ctx, screen);
        let texture = self
            .texture
            .get_or_insert_with(|| load_texture(&ctx, self.image))
            .id();
        self.draw(ui.painter(), screen, texture);

        // The right button cancels on release, not on press: otherwise the release reaches the
        // program behind the closed window and opens its context menu.
        if ctx.input(|input| input.key_pressed(Key::Escape) || input.pointer.secondary_released()) {
            close(&ctx);
            return;
        }
        let (Some(region), Some(toolbar)) = (self.region, self.toolbar(screen)) else {
            self.toolbar_since = None;
            return;
        };
        let blurred = self
            .blurred
            .get_or_insert_with(|| load_blurred(&ctx, self.image));
        let glass = Some(theme::Glass {
            texture: blurred.id(),
            screen,
        });
        let now = ctx.input(|input| input.time);
        let appeared = theme::progress(&ctx, *self.toolbar_since.get_or_insert(now));
        match draw_toolbar(ui, toolbar, glass, appeared).or_else(|| shortcut(&ctx)) {
            Some(Command::Translate(kind)) => self.translate(&ctx, region, kind),
            Some(Command::Finish(action)) => {
                *self.outcome = Some((action, region));
                close(&ctx);
            }
            Some(Command::Cancel) => close(&ctx),
            None => {}
        }
        if let Some(popup) = &mut self.popup {
            let selection = to_screen_rect(region, screen.size(), self.image.dimensions());
            let (card, close_clicked) =
                popup.show(ui, self.text_size, selection, toolbar, screen, glass);
            self.card = Some(card);
            if close_clicked {
                close(&ctx);
            }
        }
    }
}

impl Selector<'_> {
    /// Starts a translation, unless the card already shows this one.
    fn translate(&mut self, ctx: &egui::Context, region: Region, kind: Kind) {
        let is_shown = |popup: &Popup| popup.kind() == kind && !popup.has_failed();
        if self.popup.as_ref().is_some_and(is_shown) {
            return;
        }
        let font_error = self.font_error.clone();
        let check_font = move || font_error.map_or(Ok(()), |error| Err(anyhow!(error)));
        let (first, second) = (self.tasks.clone(), self.tasks.clone());
        let group = self.tasks.clone();
        let can_show = self.font_error.is_none();
        self.popup = Some(match kind {
            Kind::Text => Popup::start(
                ctx,
                move || check_font().and_then(|()| (first.read_text)(region)),
                move |text| (second.translate)(text),
            ),
            Kind::Bubble => Popup::start_bubble(
                ctx,
                move || find_group(group, region).filter(|_| can_show),
                move |is_open| {
                    check_font().and_then(|()| (first.translate_bubble)(region, is_open))
                },
                self.tasks.correct_bubble.is_some().then_some(
                    move |text: &str, is_open: &dyn Fn() -> bool| match &second.correct_bubble {
                        Some(correct) => correct(region, text, is_open),
                        None => Ok(None),
                    },
                ),
            ),
        });
    }

    /// Changes the selection. The translation of the old one, even if it is still on its way,
    /// goes away.
    fn set_region(&mut self, region: Option<Region>) {
        if region != self.region {
            self.region = region;
            self.popup = None;
        }
    }

    fn handle_mouse(&mut self, ctx: &egui::Context, screen: Rect) {
        let (position, press_origin, pressed, released) = ctx.input(|input| {
            let pointer = &input.pointer;
            (
                pointer.latest_pos(),
                pointer.press_origin(),
                pointer.primary_pressed(),
                pointer.primary_released(),
            )
        });
        let Some(position) = position else { return };

        // The mouse can move between the press and this frame.
        let origin = press_origin.unwrap_or(position);
        if pressed && !self.is_on_controls(origin, screen) {
            self.drag = Some(Drag {
                start: to_image_pixel(origin, screen.size(), self.image.dimensions()),
                original: self.region,
                kind: self.drag_kind_at(origin, screen),
            });
        }
        if let Some(drag) = &self.drag {
            let end = to_image_pixel(position, screen.size(), self.image.dimensions());
            self.set_region(drag.apply(end, self.image.dimensions()));
        }
        if released {
            self.finish_drag(ctx);
        }

        let icon = match &self.drag {
            Some(drag) => cursor_icon(drag.kind),
            None if self.is_on_controls(position, screen) => CursorIcon::Default,
            None => cursor_icon(self.drag_kind_at(position, screen)),
        };
        ctx.set_cursor_icon(icon);
    }

    /// Ends the drag, and starts the chosen translation if the selection has none. A click does not
    /// change the selection, so its card is still there.
    fn finish_drag(&mut self, ctx: &egui::Context) {
        if self.drag.take().is_some()
            && self.popup.is_none()
            && let (Some(region), Some(kind)) = (self.region, self.after_selecting)
        {
            self.translate(ctx, region, kind);
        }
    }

    /// Where the toolbar is. It is hidden without a selection and during a drag.
    fn toolbar(&self, screen: Rect) -> Option<Rect> {
        let region = self.region.filter(|_| self.drag.is_none())?;
        let selection = to_screen_rect(region, screen.size(), self.image.dimensions());
        Some(toolbar_rect(selection, screen))
    }

    /// Whether `position` is on the toolbar or on the card.
    fn is_on_controls(&self, position: Pos2, screen: Rect) -> bool {
        let card = self.card.filter(|_| self.popup.is_some());
        [self.toolbar(screen), card]
            .into_iter()
            .flatten()
            .any(|rect| rect.contains(position))
    }

    /// What a drag that starts at `position` does.
    fn drag_kind_at(&self, position: Pos2, screen: Rect) -> DragKind {
        let Some(region) = self.region else {
            return DragKind::New;
        };
        let selection = to_screen_rect(region, screen.size(), self.image.dimensions());
        // The nearest one, because the handles of a small selection overlap.
        let nearest = HANDLES
            .into_iter()
            .map(|handle| (handle, handle.position(selection).distance(position)))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        match nearest {
            Some((handle, distance)) if distance <= HANDLE_REACH => DragKind::Resize(handle),
            _ if selection.contains(position) => DragKind::Move,
            _ => DragKind::New,
        }
    }

    fn draw(&self, painter: &Painter, screen: Rect, texture: TextureId) {
        let whole_image = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        painter.image(texture, screen, whole_image, Color32::WHITE);

        let dim = Color32::from_black_alpha(128);
        let Some(region) = self.region else {
            painter.rect_filled(screen, 0.0, dim);
            return;
        };

        let selection = to_screen_rect(region, screen.size(), self.image.dimensions());
        let (left, right) = (selection.left(), selection.right());
        for around in [
            Rect::from_min_max(screen.min, pos2(screen.right(), selection.top())),
            Rect::from_min_max(pos2(screen.left(), selection.bottom()), screen.max),
            Rect::from_x_y_ranges(screen.left()..=left, selection.y_range()),
            Rect::from_x_y_ranges(right..=screen.right(), selection.y_range()),
        ] {
            painter.rect_filled(around, 0.0, dim);
        }

        let outline = [
            selection.left_top(),
            selection.right_top(),
            selection.right_bottom(),
            selection.left_bottom(),
            selection.left_top(),
        ];
        let border = Stroke::new(1.5, Color32::WHITE);
        painter.extend(Shape::dashed_line(&outline, border, 5.0, 4.0));
        for handle in HANDLES {
            painter.circle(
                handle.position(selection),
                HANDLE_RADIUS,
                Color32::WHITE,
                Stroke::new(1.0, Color32::from_gray(60)),
            );
        }
    }
}

/// Returns `None` when there are not several bubbles in `region`. It is then translated as one
/// image, which is also the best that can be done if the search fails.
fn find_group(tasks: Arc<Tasks>, region: Region) -> Option<Group> {
    let bubbles = (tasks.find_bubbles)(region).ok()?;
    (bubbles.len() > 1).then(|| Group {
        places: bubbles
            .iter()
            .map(|bubble| place_in(region, *bubble))
            .collect(),
        translate: Box::new(move |show, is_open| (tasks.translate_group)(&bubbles, show, is_open)),
    })
}

/// Where `bubble` is in `region`, which goes from (0, 0) to (1, 1).
fn place_in(region: Region, bubble: Region) -> Rect {
    let size = vec2(region.width as f32, region.height as f32);
    let offset = vec2(
        bubble.x as f32 - region.x as f32,
        bubble.y as f32 - region.y as f32,
    );
    Rect::from_min_size(
        (offset / size).to_pos2(),
        vec2(bubble.width as f32, bubble.height as f32) / size,
    )
}

impl Drag {
    /// The selection once the mouse is at `end`.
    fn apply(&self, end: (u32, u32), image: (u32, u32)) -> Option<Region> {
        let delta = (
            end.0 as i32 - self.start.0 as i32,
            end.1 as i32 - self.start.1 as i32,
        );
        match self.kind {
            // A drag that is too small, such as a click, keeps the previous selection.
            DragKind::New => region_between(self.start, end).or(self.original),
            DragKind::Move => self.original.map(|region| move_by(region, delta, image)),
            DragKind::Resize(handle) => self
                .original
                .map(|region| resize(region, handle, delta, image)),
        }
    }
}

impl Handle {
    fn position(self, selection: Rect) -> Pos2 {
        selection.center() + vec2(self.x as f32, self.y as f32) * selection.size() / 2.0
    }
}

/// The command whose keys were pressed. Esc is handled apart, because it also works without a
/// selection.
fn shortcut(ctx: &egui::Context) -> Option<Command> {
    ctx.input(|input| {
        if input.key_pressed(Key::Enter) {
            Some(Command::Translate(Kind::Bubble))
        } else if input.modifiers.is_none() && input.key_pressed(Key::T) {
            Some(Command::Translate(Kind::Text))
        // egui reports Ctrl+C as this event instead of as a key.
        } else if input.events.contains(&Event::Copy) {
            Some(Command::Finish(Action::CopyText))
        } else if input.modifiers.command && input.key_pressed(Key::S) {
            Some(Command::Finish(Action::SavePng))
        } else {
            None
        }
    })
}

/// Draws the toolbar and returns the command of the clicked button, if any.
/// `appeared` goes from 0 to 1 while the toolbar appears.
fn draw_toolbar(
    ui: &mut egui::Ui,
    toolbar: Rect,
    glass: Option<theme::Glass>,
    appeared: f32,
) -> Option<Command> {
    let toolbar = toolbar.translate(vec2(0.0, (1.0 - appeared) * 6.0));
    let ui = &mut ui.new_child(UiBuilder::new());
    ui.multiply_opacity(appeared);
    let painter = ui.painter();
    theme::floating_surface(painter, toolbar, glass, theme::accent(ui));

    let mut clicked = None;
    let mut left = toolbar.left() + TOOLBAR_PADDING;
    for (icon, tooltip, command) in BUTTONS {
        if command == Command::Cancel {
            let x = left + (SEPARATOR_WIDTH - BUTTON_GAP) / 2.0;
            let y = toolbar.shrink(TOOLBAR_PADDING + 6.0).y_range();
            painter.vline(x, y, Stroke::new(1.0, theme::PANEL_BORDER));
            left += SEPARATOR_WIDTH;
        }
        let top = toolbar.top() + TOOLBAR_PADDING;
        let rect = Rect::from_min_size(pos2(left, top), Vec2::splat(BUTTON_SIZE));
        left += BUTTON_SIZE + BUTTON_GAP;

        // Not focusable: otherwise Tab and then Enter would press a button and also translate.
        let button = ui
            .interact(rect, Id::unique(tooltip), Sense::CLICK)
            .on_hover_cursor(CursorIcon::PointingHand);
        let kind = if command == Command::Translate(Kind::Bubble) {
            ButtonKind::Main
        } else {
            ButtonKind::Flat
        };
        let foreground = theme::button(ui, rect, &button, kind);
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            icon,
            theme::icon(ICON_SIZE),
            foreground,
        );
        if button.on_hover_text(tooltip).clicked() {
            clicked = Some(command);
        }
    }
    clicked
}

/// Places the toolbar below the selection, above it if there is no room, or else inside it.
/// Its right side lines up with the selection, unless that would leave the screen.
fn toolbar_rect(selection: Rect, screen: Rect) -> Rect {
    let buttons = BUTTONS.len() as f32;
    let size = vec2(
        2.0 * TOOLBAR_PADDING
            + buttons * BUTTON_SIZE
            + (buttons - 1.0) * BUTTON_GAP
            + SEPARATOR_WIDTH,
        2.0 * TOOLBAR_PADDING + BUTTON_SIZE,
    );
    let below = selection.bottom() + TOOLBAR_GAP;
    let above = selection.top() - TOOLBAR_GAP - size.y;
    let top = if below + size.y <= screen.bottom() {
        below
    } else if above >= screen.top() {
        above
    } else {
        selection.bottom() - TOOLBAR_GAP - size.y
    };
    // `max` last, so that the left side stays visible on a very narrow screen.
    let left = (selection.right() - size.x)
        .min(screen.right() - TOOLBAR_GAP - size.x)
        .max(screen.left() + TOOLBAR_GAP);
    Rect::from_min_size(pos2(left, top), size)
}

fn load_blurred(ctx: &egui::Context, image: &RgbaImage) -> TextureHandle {
    // Small, so that the blur is fast. The graphics card enlarges it smoothly.
    let (width, height) = image.dimensions();
    let small = imageops::thumbnail(image, (width / 16).max(1), (height / 16).max(1));
    let small = imageops::blur(&small, 1.5);
    let size = [small.width() as usize, small.height() as usize];
    let image = ColorImage::from_rgba_unmultiplied(size, small.as_raw());
    ctx.load_texture("blurred", image, TextureOptions::LINEAR)
}

fn load_texture(ctx: &egui::Context, image: &RgbaImage) -> TextureHandle {
    let size = [image.width() as usize, image.height() as usize];
    let pixels = ColorImage::from_rgba_unmultiplied(size, image.as_raw());
    ctx.load_texture("screen", pixels, TextureOptions::NEAREST)
}

/// Closes the window. It is hidden first, because it is destroyed only after the event loop
/// has stopped, so it could stay on screen during OCR and translation.
fn close(ctx: &egui::Context) {
    ctx.send_viewport_cmd(ViewportCommand::Visible(false));
    ctx.send_viewport_cmd(ViewportCommand::Close);
}

fn cursor_icon(kind: DragKind) -> CursorIcon {
    match kind {
        DragKind::New => CursorIcon::Crosshair,
        DragKind::Move => CursorIcon::Move,
        DragKind::Resize(Handle { x: 0, .. }) => CursorIcon::ResizeVertical,
        DragKind::Resize(Handle { y: 0, .. }) => CursorIcon::ResizeHorizontal,
        DragKind::Resize(Handle { x, y }) if x == y => CursorIcon::ResizeNwSe,
        DragKind::Resize(_) => CursorIcon::ResizeNeSw,
    }
}

/// Converts a mouse position, in points, to the image pixel under it.
///
/// Uses the ratio of the two sizes, so it holds at any display scaling. Positions outside
/// the window, which a drag can produce, move to the nearest edge.
fn to_image_pixel(position: Pos2, window: Vec2, image: (u32, u32)) -> (u32, u32) {
    // Rounded, because 13 pixels at 125% can come back as 12.999999. `as u32` turns negative
    // numbers into 0.
    let convert = |position: f32, window: f32, image: u32| {
        ((position * image as f32 / window).round() as u32).min(image.saturating_sub(1))
    };
    (
        convert(position.x, window.x, image.0),
        convert(position.y, window.y, image.1),
    )
}

/// Converts a region of the image to the rectangle, in points, that shows it.
fn to_screen_rect(region: Region, window: Vec2, image: (u32, u32)) -> Rect {
    let scale = window / vec2(image.0 as f32, image.1 as f32);
    Rect::from_min_size(
        (vec2(region.x as f32, region.y as f32) * scale).to_pos2(),
        vec2(region.width as f32, region.height as f32) * scale,
    )
}

/// The rectangle with `a` and `b` as opposite corners, both included, or `None` if it is
/// too small.
fn region_between(a: (u32, u32), b: (u32, u32)) -> Option<Region> {
    let region = Region {
        x: a.0.min(b.0),
        y: a.1.min(b.1),
        width: a.0.abs_diff(b.0) + 1,
        height: a.1.abs_diff(b.1) + 1,
    };
    (region.width >= MIN_SIDE && region.height >= MIN_SIDE).then_some(region)
}

/// Moves `region` without changing its size or leaving the image.
fn move_by(region: Region, delta: (i32, i32), image: (u32, u32)) -> Region {
    let shift = |start: u32, delta: i32, length: u32, limit: u32| {
        start.saturating_add_signed(delta).min(limit - length)
    };
    Region {
        x: shift(region.x, delta.0, region.width, image.0),
        y: shift(region.y, delta.1, region.height, image.1),
        ..region
    }
}

/// Moves the edges that `handle` holds. They stop at the edge of the image and `MIN_SIDE`
/// before the opposite edge.
fn resize(region: Region, handle: Handle, delta: (i32, i32), image: (u32, u32)) -> Region {
    let (x, width) = resize_side(region.x, region.width, handle.x, delta.0, image.0);
    let (y, height) = resize_side(region.y, region.height, handle.y, delta.1, image.1);
    Region {
        x,
        y,
        width,
        height,
    }
}

/// `resize()` for one axis. Returns the new start and length.
fn resize_side(start: u32, length: u32, edge: i32, delta: i32, limit: u32) -> (u32, u32) {
    let end = start + length;
    match edge {
        -1 => {
            let start = start.saturating_add_signed(delta).min(end - MIN_SIDE);
            (start, end - start)
        }
        1 => {
            let end = end
                .saturating_add_signed(delta)
                .clamp(start + MIN_SIDE, limit);
            (start, end - start)
        }
        _ => (start, length),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IMAGE: (u32, u32) = (2560, 1440);
    const REGION: Region = region(100, 200, 300, 400);

    const fn region(x: u32, y: u32, width: u32, height: u32) -> Region {
        Region {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn position_is_unchanged_at_100_percent() {
        let window = vec2(2560.0, 1440.0);
        assert_eq!(to_image_pixel(pos2(0.0, 0.0), window, IMAGE), (0, 0));
        assert_eq!(
            to_image_pixel(pos2(801.0, 333.0), window, IMAGE),
            (801, 333)
        );
        assert_eq!(
            to_image_pixel(pos2(2559.0, 1439.0), window, IMAGE),
            (2559, 1439)
        );
    }

    /// Windows reports the mouse in physical pixels and egui divides them by the scaling, so
    /// every physical pixel must survive the round trip.
    #[test]
    fn every_pixel_converts_back_at_each_scaling() {
        for scaling in [1.0, 1.25, 1.5, 1.75] {
            let window = vec2(2560.0, 1440.0) / scaling;
            for x in 0..2560 {
                let y = x % 1440;
                let position = pos2(x as f32 / scaling, y as f32 / scaling);
                assert_eq!(to_image_pixel(position, window, IMAGE), (x, y), "{scaling}");
            }
        }
    }

    #[test]
    fn position_outside_the_window_moves_to_the_edge() {
        let window = vec2(2048.0, 1152.0);
        assert_eq!(to_image_pixel(pos2(-50.0, -1.0), window, IMAGE), (0, 0));
        assert_eq!(
            to_image_pixel(pos2(5000.0, 1152.0), window, IMAGE),
            (2559, 1439)
        );
    }

    #[test]
    fn region_is_drawn_where_it_was_selected() {
        let at_125 = to_screen_rect(REGION, vec2(2048.0, 1152.0), IMAGE);
        assert_eq!(
            at_125,
            Rect::from_min_size(pos2(80.0, 160.0), vec2(240.0, 320.0))
        );
    }

    #[test]
    fn all_four_drag_directions_give_the_same_region() {
        let expected = Some(region(100, 50, 201, 31));
        assert_eq!(region_between((100, 50), (300, 80)), expected);
        assert_eq!(region_between((300, 80), (100, 50)), expected);
        assert_eq!(region_between((300, 50), (100, 80)), expected);
        assert_eq!(region_between((100, 80), (300, 50)), expected);
    }

    #[test]
    fn small_drag_keeps_the_previous_selection() {
        assert_eq!(region_between((0, 0), (8, 100)), None);
        assert_eq!(region_between((0, 0), (100, 8)), None);
        assert!(region_between((0, 0), (9, 9)).is_some());

        let drag = Drag {
            start: (1000, 1000),
            original: Some(REGION),
            kind: DragKind::New,
        };
        assert_eq!(drag.apply((1003, 1003), IMAGE), Some(REGION));
        assert_eq!(
            drag.apply((1019, 1029), IMAGE),
            Some(region(1000, 1000, 20, 30))
        );
    }

    #[test]
    fn move_stops_at_the_edges_of_the_image() {
        assert_eq!(move_by(REGION, (-30, 50), IMAGE), region(70, 250, 300, 400));
        assert_eq!(move_by(REGION, (-500, -500), IMAGE), region(0, 0, 300, 400));
        assert_eq!(
            move_by(REGION, (9000, 9000), IMAGE),
            region(2260, 1040, 300, 400)
        );
    }

    #[test]
    fn each_handle_moves_only_its_own_edges() {
        let expected = [
            region(110, 220, 290, 380), // top left
            region(100, 220, 300, 380), // top
            region(100, 220, 310, 380), // top right
            region(100, 200, 310, 400), // right
            region(100, 200, 310, 420), // bottom right
            region(100, 200, 300, 420), // bottom
            region(110, 200, 290, 420), // bottom left
            region(110, 200, 290, 400), // left
        ];
        for (handle, expected) in HANDLES.into_iter().zip(expected) {
            assert_eq!(
                resize(REGION, handle, (10, 20), IMAGE),
                expected,
                "{handle:?}"
            );
        }
    }

    #[test]
    fn resize_stops_at_the_opposite_edge_and_at_the_image() {
        let [top_left, .., bottom_right] = [HANDLES[0], HANDLES[4]];
        assert_eq!(
            resize(REGION, top_left, (9000, 9000), IMAGE),
            region(390, 590, 10, 10)
        );
        assert_eq!(
            resize(REGION, top_left, (-9000, -9000), IMAGE),
            region(0, 0, 400, 600)
        );
        assert_eq!(
            resize(REGION, bottom_right, (-9000, -9000), IMAGE),
            region(100, 200, 10, 10)
        );
        assert_eq!(
            resize(REGION, bottom_right, (9000, 9000), IMAGE),
            region(100, 200, 2460, 1240)
        );
    }

    #[test]
    fn several_bubbles_are_a_group() {
        let tasks = |bubbles: Result<Vec<Region>>| {
            let bubbles = std::sync::Mutex::new(Some(bubbles));
            Arc::new(Tasks {
                find_bubbles: Box::new(move |_| bubbles.lock().unwrap().take().unwrap()),
                translate_group: Box::new(|bubbles, show, _| {
                    for (index, bubble) in bubbles.iter().enumerate() {
                        show(index, bubble.x.to_string());
                    }
                    Ok(())
                }),
                ..tasks()
            })
        };
        let (first, second) = (region(100, 200, 30, 40), region(250, 400, 150, 200));
        for bubbles in [Ok(vec![]), Ok(vec![first]), Err(anyhow!("no model"))] {
            assert!(find_group(tasks(bubbles), REGION).is_none());
        }

        let group = find_group(tasks(Ok(vec![first, second])), REGION).unwrap();
        assert_eq!(
            group.places,
            [
                Rect::from_min_max(pos2(0.0, 0.0), pos2(0.1, 0.1)),
                Rect::from_min_max(pos2(0.5, 0.5), pos2(1.0, 1.0)),
            ]
        );
        let shown = std::cell::RefCell::new(Vec::new());
        (group.translate)(
            &|index, text| shown.borrow_mut().push((index, text)),
            &|| true,
        )
        .unwrap();
        assert_eq!(
            shown.into_inner(),
            [(0, "100".to_owned()), (1, "250".to_owned())]
        );
    }

    /// Tasks that need no program and find no bubbles.
    fn tasks() -> Tasks {
        Tasks {
            find_bubbles: Box::new(|_| Ok(Vec::new())),
            translate_group: Box::new(|_, _, _| panic!("there is no group")),
            read_text: Box::new(|_| Ok("text".to_owned())),
            translate: Box::new(|text| Ok(text.to_owned())),
            translate_bubble: Box::new(|_, _| Ok("bubble".to_owned())),
            correct_bubble: None,
        }
    }

    #[test]
    fn late_translation_is_ignored_after_the_selection_changes() {
        let image = RgbaImage::new(IMAGE.0, IMAGE.1);
        let (release, wait) = std::sync::mpsc::channel::<()>();
        let wait = std::sync::Mutex::new(wait);
        let mut outcome = None;
        let mut selector = Selector {
            image: &image,
            tasks: Arc::new(Tasks {
                read_text: Box::new(move |region| {
                    if region == REGION {
                        let _ = wait.lock().unwrap().recv();
                    }
                    Ok(format!("{}", region.x))
                }),
                ..tasks()
            }),
            font_error: None,
            text_size: 18.0,
            after_selecting: None,
            texture: None,
            blurred: None,
            toolbar_since: None,
            region: Some(REGION),
            drag: None,
            popup: None,
            card: None,
            outcome: &mut outcome,
        };
        let ctx = egui::Context::default();

        selector.translate(&ctx, REGION, Kind::Text);
        selector.set_region(Some(REGION));
        assert!(selector.popup.is_some(), "the selection did not change");

        let other = region(7, 200, 300, 400);
        selector.set_region(Some(other));
        assert!(selector.popup.is_none());

        selector.translate(&ctx, other, Kind::Text);
        release.send(()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
        let popup = selector.popup.as_mut().unwrap();
        assert_eq!(popup.finished_original().as_deref(), Some("7"));

        selector.translate(&ctx, other, Kind::Bubble);
        let popup = selector.popup.as_ref().unwrap();
        assert_eq!(
            popup.kind(),
            Kind::Bubble,
            "the other button replaces the card"
        );
    }

    /// Drags from `start` to `end`, in image pixels, on a selector that already has `region`.
    /// Returns the kind of the card after each release: first the drag, then a click on the
    /// selection, and then a move of the selection.
    fn kinds_after_drags(after_selecting: Option<Kind>, end: (u32, u32)) -> [Option<Kind>; 3] {
        let image = RgbaImage::new(IMAGE.0, IMAGE.1);
        let mut outcome = None;
        let mut selector = Selector {
            image: &image,
            tasks: Arc::new(tasks()),
            font_error: None,
            text_size: 18.0,
            after_selecting,
            texture: None,
            blurred: None,
            toolbar_since: None,
            region: None,
            drag: None,
            popup: None,
            card: None,
            outcome: &mut outcome,
        };
        let ctx = egui::Context::default();
        let start = (100, 200);
        let moved = (end.0 + 50, end.1 + 50);
        [
            (DragKind::New, start, end),
            (DragKind::Move, end, end),
            (DragKind::Move, end, moved),
        ]
        .map(|(kind, start, end)| {
            let drag = Drag {
                start,
                original: selector.region,
                kind,
            };
            let had_card = selector.popup.is_some();
            let region = drag.apply(end, IMAGE);
            let is_changed = region != selector.region;
            selector.drag = Some(drag);
            selector.set_region(region);
            assert_eq!(
                selector.popup.is_some(),
                had_card && !is_changed,
                "nothing starts during the drag, and a click keeps the card"
            );
            selector.finish_drag(&ctx);
            assert!(selector.drag.is_none());
            selector.popup.as_ref().map(Popup::kind)
        })
    }

    #[test]
    fn chosen_translation_starts_after_each_drag() {
        for kind in [Some(Kind::Bubble), Some(Kind::Text), None] {
            assert_eq!(kinds_after_drags(kind, (400, 600)), [kind; 3]);
        }
    }

    #[test]
    fn nothing_starts_without_a_selection() {
        assert_eq!(
            kinds_after_drags(Some(Kind::Bubble), (103, 203)),
            [None; 3],
            "the drag was too small"
        );
    }

    const SCREEN: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(2048.0, 1152.0));

    fn toolbar_for(left: f32, top: f32, right: f32, bottom: f32) -> Rect {
        let selection = Rect::from_min_max(pos2(left, top), pos2(right, bottom));
        let toolbar = toolbar_rect(selection, SCREEN);
        assert!(SCREEN.contains_rect(toolbar), "{toolbar:?}");
        toolbar
    }

    #[test]
    fn toolbar_is_below_the_selection() {
        let toolbar = toolbar_for(500.0, 300.0, 900.0, 600.0);
        assert_eq!(toolbar.right_top(), pos2(900.0, 608.0));
    }

    #[test]
    fn toolbar_is_above_when_there_is_no_room_below() {
        let toolbar = toolbar_for(500.0, 300.0, 900.0, 1120.0);
        assert_eq!(toolbar.right_bottom(), pos2(900.0, 292.0));
    }

    #[test]
    fn toolbar_is_inside_a_selection_as_tall_as_the_screen() {
        let toolbar = toolbar_for(0.0, 0.0, 2048.0, 1152.0);
        assert_eq!(toolbar.right_bottom(), pos2(2040.0, 1144.0));
        toolbar_for(500.0, 20.0, 900.0, 1140.0);
    }

    #[test]
    fn toolbar_stays_on_screen_next_to_the_sides() {
        assert_eq!(toolbar_for(0.0, 300.0, 20.0, 320.0).left(), 8.0);
        assert_eq!(toolbar_for(2000.0, 300.0, 2048.0, 320.0).right(), 2040.0);
    }
}
