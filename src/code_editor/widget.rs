//! [`CodeEditor`]: the iced widget that draws a [`Content`] with a gutter
//! (line numbers, fold markers), optional whitespace and end-of-line
//! markers, and syntax colors, and turns input into [`Action`]s.
//!
//! Input handling follows iced 0.13's own `text_editor` widget (MIT
//! licensed, by the iced authors): focus and cursor blink, click counting,
//! drag selection, wheel scrolling, and key presses mapped through the same
//! [`Binding`] / [`KeyPress`] types, so key-binding closures written for
//! `text_editor` work unchanged.

use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::widget::text_editor::{Binding, KeyPress, Status};
use iced::{Color, Element, Font, Length, Pixels, Point, Rectangle, Size, Theme};
use iced_core::clipboard::{self, Clipboard};
use iced_core::event::{self, Event};
use iced_core::layout::{self, Layout};
use iced_core::text::{self, LineHeight, Paragraph as _, Renderer as _, Text, Wrapping};
use iced_core::widget::{self, operation, tree, Tree, Widget};
use iced_core::{alignment, keyboard, mouse, renderer, window, Shell};

use super::buffer::{display_col_between, Action, Content, Edit, Metrics};

type Renderer = iced::Renderer;
type KeyBindingFn<'a, Message> = dyn Fn(KeyPress) -> Option<Binding<Message>> + 'a;

const BLINK_MILLIS: u128 = 500;
/// Gutter cells taken by the fold marker column.
const FOLD_CELLS: usize = 2;

/// The editor widget. Build it with [`code_editor`].
pub struct CodeEditor<'a, Message> {
    content: &'a Content,
    font: Font,
    size: Option<Pixels>,
    line_height: LineHeight,
    padding: f32,
    syntax: String,
    theme: iced::highlighter::Theme,
    wrap: bool,
    line_numbers: bool,
    whitespace: bool,
    line_endings: bool,
    on_action: Option<Box<dyn Fn(Action) -> Message + 'a>>,
    key_binding: Option<Box<KeyBindingFn<'a, Message>>>,
}

/// A [`CodeEditor`] for `content`.
pub fn code_editor<Message>(content: &Content) -> CodeEditor<'_, Message> {
    CodeEditor {
        content,
        font: Font::MONOSPACE,
        size: None,
        line_height: LineHeight::default(),
        padding: 4.0,
        syntax: "txt".into(),
        theme: iced::highlighter::Theme::SolarizedDark,
        wrap: false,
        line_numbers: false,
        whitespace: false,
        line_endings: false,
        on_action: None,
        key_binding: None,
    }
}

impl<'a, Message> CodeEditor<'a, Message> {
    pub fn on_action(mut self, f: impl Fn(Action) -> Message + 'a) -> Self {
        self.on_action = Some(Box::new(f));
        self
    }
    pub fn key_binding(mut self, f: impl Fn(KeyPress) -> Option<Binding<Message>> + 'a) -> Self {
        self.key_binding = Some(Box::new(f));
        self
    }
    pub fn font(mut self, font: Font) -> Self {
        self.font = font;
        self
    }
    pub fn size(mut self, size: impl Into<Pixels>) -> Self {
        self.size = Some(size.into());
        self
    }
    pub fn padding(mut self, padding: f32) -> Self {
        self.padding = padding;
        self
    }
    /// Syntax token (file extension style, e.g. `"rs"`) and color theme.
    pub fn highlight(mut self, syntax: &str, theme: iced::highlighter::Theme) -> Self {
        self.syntax = syntax.to_string();
        self.theme = theme;
        self
    }
    pub fn wrap(mut self, on: bool) -> Self {
        self.wrap = on;
        self
    }
    pub fn line_numbers(mut self, on: bool) -> Self {
        self.line_numbers = on;
        self
    }
    pub fn whitespace(mut self, on: bool) -> Self {
        self.whitespace = on;
        self
    }
    pub fn line_endings(mut self, on: bool) -> Self {
        self.line_endings = on;
        self
    }

    fn text_size(&self, renderer: &Renderer) -> Pixels {
        self.size.unwrap_or_else(|| renderer.default_size())
    }

    fn gutter_cells(&self) -> usize {
        let numbers = if self.line_numbers {
            digits(self.content.line_count()).saturating_add(1)
        } else {
            0
        };
        numbers.saturating_add(FOLD_CELLS)
    }
}

fn digits(mut n: usize) -> usize {
    let mut d = 1usize;
    while n >= 10 {
        n /= 10;
        d = d.saturating_add(1);
    }
    d
}

#[allow(clippy::cast_precision_loss)]
fn f(v: usize) -> f32 {
    v as f32
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn cells(v: f32) -> usize {
    if v.is_finite() && v > 0.0 {
        v as usize
    } else {
        0
    }
}

#[derive(Debug, Clone, Copy)]
struct Focus {
    updated_at: Instant,
    now: Instant,
    window_focused: bool,
}

impl Focus {
    fn now() -> Self {
        let now = Instant::now();
        Self {
            updated_at: now,
            now,
            window_focused: true,
        }
    }
    fn caret_visible(&self) -> bool {
        self.window_focused
            && self
                .now
                .saturating_duration_since(self.updated_at)
                .as_millis()
                .checked_div(BLINK_MILLIS)
                .is_some_and(|phase| phase % 2 == 0)
    }
}

#[derive(Default)]
struct State {
    focus: Option<Focus>,
    last_click: Option<mouse::Click>,
    dragging: bool,
    partial_scroll: f32,
}

impl operation::Focusable for State {
    fn is_focused(&self) -> bool {
        self.focus.is_some()
    }
    fn focus(&mut self) {
        self.focus = Some(Focus::now());
    }
    fn unfocus(&mut self) {
        self.focus = None;
    }
}

struct Palette {
    background: Color,
    text: Color,
    dim: Color,
    gutter: Color,
    gutter_text: Color,
    current_line: Color,
    selection: Color,
    caret: Color,
}

fn palette(theme: &Theme) -> Palette {
    let p = theme.extended_palette();
    let text = p.background.base.text;
    Palette {
        background: p.background.base.color,
        text,
        dim: Color { a: 0.35, ..text },
        gutter: p.background.weak.color,
        gutter_text: Color { a: 0.55, ..text },
        current_line: Color { a: 0.06, ..text },
        selection: Color {
            a: 0.45,
            ..p.primary.base.color
        },
        caret: text,
    }
}

impl<'a, Message> Widget<Message, Theme, Renderer> for CodeEditor<'a, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size {
            width: Length::Fill,
            height: Length::Fill,
        }
    }

    fn layout(
        &self,
        _tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let size = limits.width(Length::Fill).height(Length::Fill).max();
        let text_size = self.text_size(renderer);
        let probe = <Renderer as text::Renderer>::Paragraph::with_text(Text {
            content: "M",
            bounds: Size::INFINITY,
            size: text_size,
            line_height: self.line_height,
            font: self.font,
            horizontal_alignment: alignment::Horizontal::Left,
            vertical_alignment: alignment::Vertical::Top,
            shaping: text::Shaping::Basic,
            wrapping: Wrapping::None,
        });
        let char_width = probe.min_width().max(1.0);
        let line_height = f32::from(self.line_height.to_absolute(text_size)).max(1.0);
        let gutter_width = f(self.gutter_cells()) * char_width + char_width * 0.5;
        let inner_w = (size.width - self.padding * 2.0 - gutter_width).max(char_width);
        let inner_h = (size.height - self.padding * 2.0).max(line_height);
        self.content.set_view_metrics(
            Metrics {
                char_width,
                line_height,
                gutter_width,
                text_cols: cells(inner_w / char_width).max(1),
                rows: cells(inner_h / line_height).max(1),
            },
            self.wrap,
        );
        layout::Node::new(size)
    }

    fn on_event(
        &mut self,
        tree: &mut Tree,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) -> event::Status {
        let Some(on_action) = self.on_action.as_ref() else {
            return event::Status::Ignored;
        };
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        let origin = Point::new(bounds.x + self.padding, bounds.y + self.padding);

        match event {
            Event::Window(window::Event::Unfocused) => {
                if let Some(focus) = &mut state.focus {
                    focus.window_focused = false;
                }
                event::Status::Ignored
            }
            Event::Window(window::Event::Focused) => {
                if let Some(focus) = &mut state.focus {
                    focus.window_focused = true;
                    focus.updated_at = Instant::now();
                    shell.request_redraw(window::RedrawRequest::NextFrame);
                }
                event::Status::Ignored
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                if let Some(focus) = &mut state.focus {
                    if focus.window_focused {
                        focus.now = now;
                        let elapsed = now.saturating_duration_since(focus.updated_at).as_millis();
                        let wait = BLINK_MILLIS.saturating_sub(elapsed % BLINK_MILLIS);
                        let wait = u64::try_from(wait).unwrap_or(500);
                        let at = now.checked_add(Duration::from_millis(wait)).unwrap_or(now);
                        shell.request_redraw(window::RedrawRequest::At(at));
                    }
                }
                event::Status::Ignored
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let Some(pos) = cursor.position_in(bounds) else {
                    if state.focus.is_some() {
                        state.focus = None;
                        state.dragging = false;
                    }
                    return event::Status::Ignored;
                };
                let local = Point::new(pos.x - self.padding, pos.y - self.padding);
                state.focus = Some(Focus::now());
                let m = self.content.metrics();
                if local.x < m.gutter_width {
                    // Fold margin: toggle the fold headed by the clicked row.
                    let row = cells(local.y.max(0.0) / m.line_height);
                    let (rows, _) = self.content.visible_rows();
                    if let Some((r, _)) = rows.get(row) {
                        if r.seg == 0 && self.content.fold_end(r.line).is_some() {
                            shell.publish(on_action(Action::ToggleFold(r.line)));
                            return event::Status::Captured;
                        }
                    }
                }
                let click = mouse::Click::new(local, mouse::Button::Left, state.last_click);
                let action = match click.kind() {
                    mouse::click::Kind::Single => Action::Click(local),
                    mouse::click::Kind::Double => Action::SelectWord,
                    mouse::click::Kind::Triple => Action::SelectLine,
                };
                state.last_click = Some(click);
                state.dragging = matches!(click.kind(), mouse::click::Kind::Single);
                shell.publish(on_action(action));
                event::Status::Captured
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                state.dragging = false;
                event::Status::Ignored
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) if state.dragging => {
                // Clamp to the widget so dragging past an edge still selects.
                let x = position.x.clamp(bounds.x, bounds.x + bounds.width);
                let y = position.y.clamp(bounds.y, bounds.y + bounds.height - 1.0);
                shell.publish(on_action(Action::Drag(Point::new(
                    x - origin.x,
                    y - origin.y,
                ))));
                event::Status::Captured
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) if cursor.is_over(bounds) => {
                let lines = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => {
                        if y.abs() > 0.0 {
                            y.signum() * -(y.abs() * 3.0).max(1.0)
                        } else {
                            0.0
                        }
                    }
                    mouse::ScrollDelta::Pixels { y, .. } => -y / self.content.metrics().line_height,
                } + state.partial_scroll;
                state.partial_scroll = lines.fract();
                #[allow(clippy::cast_possible_truncation)]
                let whole = lines.trunc() as i32;
                if whole != 0 {
                    shell.publish(on_action(Action::Scroll { lines: whole }));
                }
                event::Status::Captured
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modifiers,
                text,
                ..
            }) => {
                let status = if state.focus.is_some() {
                    Status::Focused
                } else {
                    Status::Active
                };
                let press = KeyPress {
                    key,
                    modifiers,
                    text,
                    status,
                };
                let binding = match &self.key_binding {
                    Some(f) => f(press),
                    None => Binding::from_key_press(press),
                };
                let Some(binding) = binding else {
                    return event::Status::Ignored;
                };
                apply_binding(
                    binding,
                    self.content,
                    state,
                    on_action.as_ref(),
                    clipboard,
                    shell,
                );
                if let Some(focus) = &mut state.focus {
                    focus.updated_at = Instant::now();
                }
                event::Status::Captured
            }
            _ => event::Status::Ignored,
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        use iced_core::Renderer as _;

        let state = tree.state.downcast_ref::<State>();
        let pal = palette(theme);
        let bounds = layout.bounds();
        let m = self.content.metrics();
        let size = self.text_size(renderer);
        let cw = m.char_width;
        let lh = m.line_height;
        let origin = Point::new(bounds.x + self.padding, bounds.y + self.padding);
        let text_x = origin.x + m.gutter_width;
        let text_clip = Rectangle {
            x: text_x,
            y: bounds.y,
            width: (bounds.x + bounds.width - text_x).max(0.0),
            height: bounds.height,
        };

        renderer.fill_quad(
            renderer::Quad {
                bounds,
                ..renderer::Quad::default()
            },
            pal.background,
        );
        renderer.fill_quad(
            renderer::Quad {
                bounds: Rectangle {
                    x: bounds.x,
                    y: bounds.y,
                    width: self.padding + m.gutter_width,
                    height: bounds.height,
                },
                ..renderer::Quad::default()
            },
            pal.gutter,
        );

        let (rows, left_col) = self.content.visible_rows();
        let cursor = self.content.cursor();
        let selection = self.content.selection_range();
        let crlf = self.content.uses_crlf();
        let number_cells = self.gutter_cells().saturating_sub(FOLD_CELLS);

        let draw_text = |renderer: &mut Renderer,
                         content: String,
                         x: f32,
                         y: f32,
                         color: Color,
                         clip: Rectangle,
                         sz: Pixels| {
            // Basic shaping keeps ASCII on the cell grid (Advanced would form
            // ligatures such as "fi" and shift the rest of the run); other
            // scripts need Advanced shaping and font fallback.
            let shaping = if content.is_ascii() {
                text::Shaping::Basic
            } else {
                text::Shaping::Advanced
            };
            renderer.fill_text(
                Text {
                    content,
                    bounds: Size::new(f32::INFINITY, lh),
                    size: sz,
                    line_height: self.line_height,
                    font: self.font,
                    horizontal_alignment: alignment::Horizontal::Left,
                    vertical_alignment: alignment::Vertical::Top,
                    shaping,
                    wrapping: Wrapping::None,
                },
                Point::new(x, y),
                color,
                clip,
            );
        };
        let col_x = |col: usize| text_x + (f(col) - f(left_col)) * cw;

        for (i, (row, range)) in rows.iter().enumerate() {
            let y = origin.y + f(i) * lh;
            if y > bounds.y + bounds.height {
                break;
            }
            let Some(line) = self.content.line(row.line) else {
                continue;
            };
            let seg_text = line.get(range.clone()).unwrap_or("");

            if row.line == cursor.line {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: Rectangle {
                            x: text_x,
                            y,
                            width: text_clip.width,
                            height: lh,
                        },
                        ..renderer::Quad::default()
                    },
                    pal.current_line,
                );
            }

            // Gutter: number on the first segment, then the fold marker.
            if row.seg == 0 {
                if self.line_numbers {
                    let n = row.line.saturating_add(1).to_string();
                    let pad = number_cells.saturating_sub(1).saturating_sub(n.len());
                    let color = if row.line == cursor.line {
                        pal.text
                    } else {
                        pal.gutter_text
                    };
                    draw_text(renderer, n, origin.x + f(pad) * cw, y, color, bounds, size);
                }
                if self.content.fold_end(row.line).is_some() {
                    let marker = if self.content.is_folded(row.line) {
                        "▸"
                    } else {
                        "▾"
                    };
                    draw_text(
                        renderer,
                        marker.into(),
                        origin.x + f(number_cells) * cw,
                        y,
                        pal.gutter_text,
                        bounds,
                        size,
                    );
                }
            }

            // Selection on this row.
            if let Some((a, b)) = selection {
                if a.line <= row.line && row.line <= b.line {
                    let s = if a.line == row.line {
                        a.col.max(range.start)
                    } else {
                        range.start
                    };
                    let e = if b.line == row.line {
                        b.col.min(range.end)
                    } else {
                        range.end
                    };
                    let is_last_seg = range.end >= line.len();
                    let past_eol = b.line > row.line && is_last_seg;
                    if s < e || past_eol {
                        let sc = display_col_between(&line, range.start, s);
                        let ec = display_col_between(&line, range.start, e.max(s));
                        let extra = if past_eol { 1 } else { 0 };
                        let x0 = col_x(sc).max(text_x);
                        let x1 = col_x(ec.saturating_add(extra));
                        if x1 > x0 {
                            renderer.fill_quad(
                                renderer::Quad {
                                    bounds: Rectangle {
                                        x: x0,
                                        y,
                                        width: x1 - x0,
                                        height: lh,
                                    },
                                    ..renderer::Quad::default()
                                },
                                pal.selection,
                            );
                        }
                    }
                }
            }

            // Text, span by span, split at tabs so columns stay exact.
            let spans = self
                .content
                .highlight_spans(row.line, &self.syntax, self.theme);
            let mut drawn_to = range.start;
            let mut pieces: Vec<(std::ops::Range<usize>, Option<Color>)> = Vec::new();
            for (r, color) in spans {
                let s = r.start.max(range.start);
                let e = r.end.min(range.end);
                if s >= e {
                    continue;
                }
                if s > drawn_to {
                    pieces.push((drawn_to..s, None));
                }
                pieces.push((s..e, color));
                drawn_to = e;
            }
            if drawn_to < range.end {
                pieces.push((drawn_to..range.end, None));
            }
            for (r, color) in pieces {
                let chunk = line.get(r.clone()).unwrap_or("");
                let mut start = r.start;
                for part in chunk.split('\t') {
                    if !part.is_empty() {
                        let col = display_col_between(&line, range.start, start);
                        draw_text(
                            renderer,
                            part.to_string(),
                            col_x(col),
                            y,
                            color.unwrap_or(pal.text),
                            text_clip,
                            size,
                        );
                    }
                    start = start.saturating_add(part.len()).saturating_add(1);
                }
            }

            // Whitespace and end-of-line markers.
            if self.whitespace {
                for (b, c) in seg_text.char_indices() {
                    let marker = match c {
                        ' ' => "·",
                        '\t' => "→",
                        _ => continue,
                    };
                    let col =
                        display_col_between(&line, range.start, range.start.saturating_add(b));
                    draw_text(
                        renderer,
                        marker.into(),
                        col_x(col),
                        y,
                        pal.dim,
                        text_clip,
                        size,
                    );
                }
            }
            let is_last_seg = range.end >= line.len();
            if is_last_seg {
                let end_col = display_col_between(&line, range.start, line.len());
                let mut after = end_col.saturating_add(1);
                if self.content.is_folded(row.line) {
                    draw_text(
                        renderer,
                        "⋯".into(),
                        col_x(after),
                        y,
                        pal.dim,
                        text_clip,
                        size,
                    );
                    after = after.saturating_add(2);
                }
                let is_final_line = row.line.saturating_add(1) >= self.content.line_count();
                if self.line_endings && !is_final_line {
                    let label = if crlf { "CRLF" } else { "LF" };
                    draw_text(
                        renderer,
                        label.into(),
                        col_x(after),
                        y + lh * 0.15,
                        pal.dim,
                        text_clip,
                        Pixels(size.0 * 0.7),
                    );
                }
            }

            // Caret.
            let caret_here = cursor.line == row.line
                && cursor.col >= range.start
                && (cursor.col < range.end || is_last_seg);
            if caret_here && state.focus.as_ref().is_some_and(Focus::caret_visible) {
                let col = display_col_between(&line, range.start, cursor.col);
                let x = col_x(col);
                if x >= text_x {
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: Rectangle {
                                x,
                                y,
                                width: 2.0,
                                height: lh,
                            },
                            ..renderer::Quad::default()
                        },
                        pal.caret,
                    );
                }
            }
        }
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        let bounds = layout.bounds();
        match cursor.position_in(bounds) {
            Some(p) if p.x - self.padding < self.content.metrics().gutter_width => {
                mouse::Interaction::Pointer
            }
            Some(_) => mouse::Interaction::Text,
            None => mouse::Interaction::default(),
        }
    }

    fn operate(
        &self,
        tree: &mut Tree,
        _layout: Layout<'_>,
        _renderer: &Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        let state = tree.state.downcast_mut::<State>();
        operation.focusable(state, None);
    }
}

fn apply_binding<Message>(
    binding: Binding<Message>,
    content: &Content,
    state: &mut State,
    on_action: &dyn Fn(Action) -> Message,
    clipboard: &mut dyn Clipboard,
    shell: &mut Shell<'_, Message>,
) {
    let mut publish = |action| shell.publish(on_action(action));
    match binding {
        Binding::Unfocus => {
            state.focus = None;
            state.dragging = false;
        }
        Binding::Copy => {
            if let Some(sel) = content.selection() {
                clipboard.write(clipboard::Kind::Standard, sel);
            }
        }
        Binding::Cut => {
            if let Some(sel) = content.selection() {
                clipboard.write(clipboard::Kind::Standard, sel);
                publish(Action::Edit(Edit::Delete));
            }
        }
        Binding::Paste => {
            if let Some(text) = clipboard.read(clipboard::Kind::Standard) {
                publish(Action::Edit(Edit::Paste(Arc::new(text))));
            }
        }
        Binding::Move(m) => publish(Action::Move(m)),
        Binding::Select(m) => publish(Action::Select(m)),
        Binding::SelectWord => publish(Action::SelectWord),
        Binding::SelectLine => publish(Action::SelectLine),
        Binding::SelectAll => publish(Action::SelectAll),
        Binding::Insert(c) => publish(Action::Edit(Edit::Insert(c))),
        Binding::Enter => publish(Action::Edit(Edit::Enter)),
        Binding::Backspace => publish(Action::Edit(Edit::Backspace)),
        Binding::Delete => publish(Action::Edit(Edit::Delete)),
        Binding::Sequence(seq) => {
            for b in seq {
                apply_binding(b, content, state, on_action, clipboard, shell);
            }
        }
        Binding::Custom(message) => shell.publish(message),
    }
}

impl<'a, Message: 'a> From<CodeEditor<'a, Message>> for Element<'a, Message> {
    fn from(editor: CodeEditor<'a, Message>) -> Self {
        Element::new(editor)
    }
}
