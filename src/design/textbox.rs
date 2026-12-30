//! Settings fields share their frame with search. Keep the original TextEdit
//! response so selection, focus, Enter and disabled state work as usual.
use super::*;

pub const TEXT_BOX_HEIGHT: f32 = 34.;
const INSET: i8 = 10;

pub(super) fn input_frame(bounds: Rect, focused: bool, hovered: bool) -> epaint::RectShape {
    let c = swatch();
    let border = if focused {
        c.accent
    } else if hovered {
        c.sub
    } else {
        c.control_border()
    };
    epaint::RectShape::new(
        bounds,
        radius(8),
        c.input,
        Stroke::new(1_f32, border),
        StrokeKind::Inside,
    )
}

pub struct TextBox<'a> {
    edit: TextEdit<'a>,
    secret: bool,
}

impl<'a> TextBox<'a> {
    pub fn new(value: &'a mut String, limit: usize) -> Self {
        Self {
            edit: TextEdit::singleline(value)
                .char_limit(limit)
                .desired_width(f32::INFINITY)
                .min_size(vec2(0., TEXT_BOX_HEIGHT))
                .margin(Margin::symmetric(INSET, 0))
                .vertical_align(Align::Center),
            secret: false,
        }
    }

    pub fn multiline(value: &'a mut String, limit: usize, rows: usize) -> Self {
        Self {
            edit: TextEdit::multiline(value)
                .char_limit(limit)
                .desired_width(f32::INFINITY)
                .desired_rows(rows)
                .margin(Margin::symmetric(INSET, 8))
                .vertical_align(Align::Min),
            secret: false,
        }
    }

    pub fn secret(value: &'a mut String, limit: usize) -> Self {
        let mut field = Self::new(value, limit);
        field.edit = field.edit.password(true);
        field.secret = true;
        field
    }

    pub fn hint(mut self, text: &str) -> Self {
        self.edit = self.edit.hint_text(RichText::new(text).color(swatch().sub));
        self
    }

    /// Outer width, including padding. By default fill the current column.
    pub fn width(mut self, width: f32) -> Self {
        self.edit = self
            .edit
            .desired_width((width - 2. * f32::from(INSET)).max(1.));
        self
    }

    pub fn id_salt(mut self, salt: impl std::hash::Hash) -> Self {
        self.edit = self.edit.id_salt(salt);
        self
    }
}

impl Widget for TextBox<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let frame = ui.painter().add(Shape::Noop);
        let response = self
            .edit
            .font(FontId::proportional(14.))
            .text_color(swatch().text)
            .frame(false)
            .ui(ui);
        ui.painter().set(
            frame,
            input_frame(response.rect, response.has_focus(), response.hovered()),
        );
        // Never keep previous plaintext passwords or recovery codes in undo history.
        if self.secret
            && let Some(mut state) = TextEdit::load_state(ui.ctx(), response.id)
        {
            state.clear_undoer();
            TextEdit::store_state(ui.ctx(), response.id, state);
        }
        response
    }
}
