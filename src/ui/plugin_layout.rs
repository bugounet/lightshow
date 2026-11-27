use super::*;
use crate::setup_page::SetupPage;

#[path = "../hue/illustration.rs"]
mod illustration;

pub fn setup_capacity(height: i32, has_text: bool) -> usize {
    let first_row = 111 + 115 + if has_text { 64 } else { 0 };
    ((height - 62 - first_row - 76) / 40).max(1) as usize
}

pub fn page(s: &mut Scene, v: &View, w: i32, h: i32, editor: &Editor) {
    let plugin = v.outputs.iter().find(|p| p.id == v.selected_output);
    let title = plugin.map_or("", |p| p.name.as_str());
    let empty = SetupPage::default();
    let page = v.setup_content.as_ref().unwrap_or(&empty);
    let left = 24;
    let top = 111;
    let footer = h - 62;
    let art_w = (w * 34 / 100).clamp(280, 420);
    let x = left + art_w + 32;
    let width = w - x - 24;
    let card = Rect::new(left, top, art_w, footer - top - 18);
    s.round(card, 22, [35, 44, 55]);
    s.text(
        Rect::new(left + 22, top + 13, art_w - 44, 35),
        title,
        19,
        600,
        INK,
    );
    if plugin.is_some_and(|p| p.id == crate::effect_plugins::HUE) {
        illustration::draw(s, card, &page.illustration, editor.phase);
    }
    let title = if page.title.is_empty() {
        tr!("Setup", "Configuration")
    } else {
        &page.title
    };
    s.text(Rect::new(x, top, width, 40), title, 26, 650, INK);
    s.wrap(Rect::new(x, top + 48, width, 62), &page.description);
    let mut y = top + 115;
    if !page.text_label.is_empty() {
        s.label(x, y, width, &page.text_label);
        s.input(100, Rect::new(x, y + 23, width, 32), vec![], "");
        y += 64;
    }
    let capacity = setup_capacity(h, !page.text_label.is_empty());
    let first = editor
        .setup_first
        .min(page.controls.len().saturating_sub(capacity));
    for c in page.controls.iter().skip(first).take(capacity) {
        let caption = match c.checked {
            Some(true) => format!("☑   {}", c.label),
            Some(false) => format!("☐   {}", c.label),
            None => c.label.clone(),
        };
        if c.command.is_null() && c.system_panel.is_none() {
            s.label(x + 10, y + 7, width - 20, &caption);
        } else {
            s.button(
                Rect::new(x, y, width, 33),
                &caption,
                c.checked == Some(true),
                Click::Plugin(c.clone()),
            );
        }
        y += 40;
    }
    if page.controls.len() > capacity {
        s.button(
            Rect::new(x, footer - 76, 56, 29),
            "↑",
            false,
            Click::ScrollSetup(-1),
        );
        s.button(
            Rect::new(x + 63, footer - 76, 56, 29),
            "↓",
            false,
            Click::ScrollSetup(1),
        );
        s.label(
            x + 140,
            footer - 72,
            width - 145,
            format!(
                "{}–{} / {}",
                first + 1,
                first + capacity,
                page.controls.len()
            ),
        );
    }
    let status = if v.setup_pending && page.status.is_empty() {
        tr!("Connecting…", "Connexion en cours…")
    } else {
        &page.status
    };
    s.wrap(Rect::new(x, footer - 40, width, 40), status);
    if page.title.is_empty() && !v.setup_pending {
        s.button(
            Rect::new(x, y, width, 34),
            tr!("Retry", "Réessayer"),
            false,
            Click::Send(Action::OpenPluginSetup),
        );
    }
}
