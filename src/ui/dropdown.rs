use super::*;

const ROW: i32 = 29;
const PAD: i32 = 4;

pub struct Dropdown {
    pub id: u16,
    pub active: usize,
    first: usize,
    pub rect: Rect,
    rows: usize,
}
impl Dropdown {
    pub fn open(input: &Input) -> Self {
        let active = input
            .options
            .iter()
            .position(|c| c.id == input.value)
            .unwrap_or(0);
        Self {
            id: input.id,
            active,
            first: 0,
            rect: Rect::default(),
            rows: 1,
        }
    }
    pub fn row_at(&self, x: i32, y: i32) -> Option<usize> {
        let offset = y - self.rect.top - PAD;
        if self.rect.has(x, y) && (0..self.rows as i32 * ROW).contains(&offset) {
            Some(self.first + (offset / ROW) as usize)
        } else {
            None
        }
    }
    pub fn draw(
        &mut self,
        scene: &mut Scene,
        input: &Input,
        height: i32,
        cursor: Option<(i32, i32)>,
    ) {
        let field = input.rect;
        let below = height - field.bottom - 6;
        let above = field.top - 6;
        let want = input.options.len().min(8) as i32;
        let upward = below < want * ROW + 2 * PAD && above > below;
        let space = if upward { above } else { below };
        self.rows = want.min(((space - 2 * PAD) / ROW).max(1)) as usize;
        self.active = self.active.min(input.options.len().saturating_sub(1));
        self.first = self
            .first
            .min(self.active)
            .max((self.active + 1).saturating_sub(self.rows))
            .min(input.options.len() - self.rows);
        let h = self.rows as i32 * ROW + 2 * PAD;
        let y = if upward {
            field.top - 3 - h
        } else {
            field.bottom + 3
        };
        self.rect = Rect::new(field.left, y, field.w(), h);
        scene.round(self.rect, 7, ACCENT);
        scene.round(
            Rect::new(field.left + 1, y + 1, field.w() - 2, h - 2),
            7,
            PANEL,
        );
        let hover = cursor.and_then(|(x, y)| self.row_at(x, y));
        for row in 0..self.rows {
            let i = self.first + row;
            let choice = &input.options[i];
            let top = y + PAD + row as i32 * ROW;
            if hover == Some(i) || self.active == i {
                scene.round(
                    Rect::new(field.left + 3, top, field.w() - 6, ROW),
                    4,
                    SURFACE,
                );
            }
            if choice.id == input.value {
                scene.dot(field.left + 12, top + ROW / 2, 3, ACCENT);
            }
            scene.text(
                Rect::new(field.left + 23, top, field.w() - 34, ROW),
                &choice.name,
                15,
                400,
                INK,
            );
        }
        if self.rows < input.options.len() {
            let track = self.rows as i32 * ROW;
            let thumb = (track * self.rows as i32 / input.options.len() as i32).max(10);
            let pos =
                (track - thumb) * self.first as i32 / (input.options.len() - self.rows) as i32;
            scene.round(
                Rect::new(field.right - 5, y + PAD + pos, 2, thumb),
                1,
                MUTED,
            );
        }
    }
}
