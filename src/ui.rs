//! Windows lighting desk. Window messages drive editing and the preview.
//! The controller updates the musical clock and Hue output independently.
mod layout;
mod region;
mod window_state;
pub(crate) mod win32;
use crate::ui_model::{Action, Controller};
use layout::{Click, Face, Input, Scene, Shape, Slider};
use std::{cell::RefCell, collections::HashMap, mem, ptr};
use win32::*;

const WINDOW_DATA: i32 = -21;
const TIMER: usize = 1;
struct DeskFont(Handle, &'static str);

impl DeskFont {
    fn load(bytes: &'static [u8], name: &'static str) -> Self {
        let mut count = 0;
        Self(unsafe { AddFontMemResourceEx(bytes.as_ptr(), bytes.len() as u32, ptr::null_mut(), &mut count) },name)
    }
    fn family(&self) -> &'static str {
        if self.0 != 0 { self.1 } else { "Segoe UI" }
    }
}
impl Drop for DeskFont {
    fn drop(&mut self) {
        if self.0 != 0 { unsafe { RemoveFontMemResourceEx(self.0); } }
    }
}

struct Native {
    hwnd: Handle,
    rect: Rect,
    dpi: i32,
    value: String,
    visible: bool,
}
enum Drag {
    Tableau(usize),
    Lamp(String, f32, f32),
    Slider(Slider),
    Drop(usize),
}
struct App {
    last_window_state: Option<window_state::WindowState>,
    ctrl: Box<dyn Controller>,
    hwnd: Handle,
    dpi: i32,
    page: usize,
    editor: layout::Editor,
    last_current: usize,
    animation_start: std::time::Instant,
    setup_title: String,
    tab_started: Option<std::time::Instant>,
    clicked: Option<(usize, Rect, std::time::Instant)>,
    options: bool,
    spot_point: Option<(f32, f32, f32)>,
    spot_isolated: bool,
    spot_wheel: [i32; 2],
    scene: Scene,
    dropdown: Option<layout::Dropdown>,
    native: HashMap<u16, Native>,
    fonts: HashMap<(i32, i32, Face), Handle>,
    title_face: DeskFont,
    typeface: DeskFont,
    input_background: Handle,
    drag: Option<Drag>,
    keyboard_drop: Option<usize>,
    focus: Option<usize>,
    custom_colors: [u32; 16],
    picker: Option<region::Picker>,
}
fn color(c: [u8; 3]) -> u32 {
    u32::from(c[0]) | (u32::from(c[1]) << 8) | (u32::from(c[2]) << 16)
}
fn ratio(n: i32, from: i32, to: i32) -> i32 {
    ((i64::from(n) * i64::from(to)) / i64::from(from)) as i32
}
impl App {
    fn font(&mut self, size: i32, weight: i32, face: Face) -> Handle {
        *self.fonts.entry((size, weight, face)).or_insert_with(|| unsafe {
            CreateFontW(
                -size,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                1,
                0,
                0,
                4, // Grayscale smoothing on the device-resolution back buffer.
                0,
                wide(match face {
                    Face::Body => self.typeface.family(),
                    Face::Heading => self.title_face.family(),
                    Face::Icon => "Segoe MDL2 Assets",
                }).as_ptr(),
            )
        })
    }
    unsafe fn sync(&mut self) {
        if IsIconic(self.hwnd) != 0 {
            self.update_spot(None, false);
            return;
        }
        let mut bounds = Rect::default();
        GetClientRect(self.hwnd, &mut bounds);
        // Keep the desk within a laptop display when Windows scaling is enabled.
        let system_dpi = GetDpiForWindow(self.hwnd).max(96) as i32;
        self.dpi = system_dpi
            .min(bounds.w() * 96 / 890)
            .min(bounds.h() * 96 / 615)
            .max(48);
        let w = ratio(bounds.w(), self.dpi, 96);
        let h = ratio(bounds.h(), self.dpi, 96);
        if w < 500 || h < 400 {
            return;
        }
        let v = self.ctrl.snapshot();
        let cursor = self.client_cursor();
        let spot_tip = cursor.is_some_and(|(x, y)| self.scene.spot_help.is_some_and(|r| r.has(x, y)));
        if v.current != self.last_current {
            if let Some(n) = self.native.get(&150) {
                if n.hwnd == GetFocus() { SetFocus(self.hwnd); }
            }
            self.last_current = v.current;
            let capacity = ((h - 284) / 40).max(1) as usize;
            if v.current < self.editor.first { self.editor.first = v.current; }
            if v.current >= self.editor.first + capacity { self.editor.first = v.current + 1 - capacity; }
            self.editor.layer = 0;
        }
        self.editor.first = self.editor.first.min(v.tableaux.len().saturating_sub(((h-284)/40).max(1) as usize));
        let pad = self.editor.pad;
        self.editor.layer = self.editor.layer.min(v.layers[pad].len() + usize::from(v.pads[pad].is_some()));
        self.editor.phase = (self.animation_start.elapsed().as_secs_f32()/1.9).fract();
        if let Some(page) = &v.setup_content {
            if self.setup_title != page.title {
                self.setup_title = page.title.clone();
                self.editor.setup_first = 0;
            }
        }
        let focus_window = GetFocus();
        let canvas_focus = self.focus.filter(|_| focus_window == self.hwnd);
        self.scene = layout::build(&v, self.page, w, h, canvas_focus, self.options, spot_tip, &self.editor);
        if self.dropdown.is_none() {
            if let Some((r, _)) = cursor.and_then(|(x,y)| self.scene.hits.iter().rev().find(|(r,_)| r.has(x,y))) {
                self.scene.button_feedback(*r, false);
            }
        }
        if let Some((page, r, start)) = self.clicked {
            if page == self.page && start.elapsed().as_millis() < 180 {
                if self.scene.hits.iter().any(|(hit,_)| *hit == r) {
                    self.scene.button_feedback(r, true);
                }
            } else { self.clicked = None; }
        }
        let point = cursor.and_then(|(x, y)| self.spot_at(x, y));
        self.update_spot(point, point.is_some() && Self::spot_isolation(&v));
        let inputs = mem::take(&mut self.scene.inputs);
        for input in inputs.iter().filter(|input| matches!(input.id, 100 | 150)) {
            let focused = self.native.get(&input.id).is_some_and(|n| n.hwnd == focus_window);
            let hovered = cursor.is_some_and(|(x, y)| input.rect.has(x, y));
            self.scene.text_field(input.rect, focused, hovered);
        }
        if let Some(open) = &mut self.dropdown {
            if let Some(input) = inputs.iter().find(|input| input.id == open.id && !input.options.is_empty()) {
                open.draw(&mut self.scene,input,h,cursor);
            } else { self.dropdown = None; }
        }
        let show_edit = |input: &Input| {
            matches!(input.id,100 | 150) && !self.dropdown.as_ref().is_some_and(|d| {
                let (a,b) = (d.rect,input.rect);
                a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
            })
        };
        let edits: Vec<_> = inputs.iter().filter(|input| show_edit(input)).collect();
        for (id,n) in &mut self.native {
            if n.visible && !edits.iter().any(|input| input.id == *id) {
                ShowWindow(n.hwnd,0);
                n.visible = false;
            }
        }
        for input in edits { self.update_input(input); }
        self.scene.inputs = inputs;
        InvalidateRect(self.hwnd, ptr::null(), 0);
    }
    unsafe fn update_input(&mut self, spec: &Input) {
        if !self.native.contains_key(&spec.id) {
            let hwnd = CreateWindowExW(0, wide("EDIT").as_ptr(), wide("").as_ptr(),
                0x40000000 | 0x10000 | 0x80, 0,0,10,30,self.hwnd,spec.id as Handle,
                GetModuleHandleW(ptr::null()),ptr::null_mut());
            if hwnd == 0 { return; }
            SendMessageW(hwnd,0xc5,64,0);
            self.native.insert(spec.id,Native { hwnd, rect:Rect::default(), value:String::new(), visible:false, dpi:0 });
        }
        let font = self.font(ratio(15,96,self.dpi),400,Face::Body);
        let n = self.native.get_mut(&spec.id).unwrap();
        if n.rect != spec.rect || n.dpi != self.dpi {
            let px = |v| ratio(v,96,self.dpi);
            let r = spec.rect;
            SendMessageW(n.hwnd,0x30,font as usize,1);
            // The canvas draws the padded frame. The borderless EDIT owns the text line and caret.
            SendMessageW(n.hwnd, 0xd3, 3, 0); // EM_SETMARGINS: zero on both sides.
            let mut text_height = px(20).max(1);
            let dc = GetDC(n.hwnd);
            if dc != 0 {
                let old = SelectObject(dc, font);
                let mut line = Rect::default();
                if DrawTextW(dc, wide("Mg").as_ptr(), 2, &mut line, 0x400 | 0x20) > 0 {
                    text_height = line.h();
                }
                SelectObject(dc, old);
                ReleaseDC(n.hwnd, dc);
            }
            let height = text_height.clamp(1, px(r.h() - 4).max(1));
            let left = px(r.left + 11);
            let top = px(r.top) + (px(r.h()) - height) / 2;
            MoveWindow(n.hwnd, left, top, (px(r.right - 11) - left).max(1), height, 1);
            n.dpi = self.dpi;
            n.rect = r;
        }
        if n.value != spec.value && GetFocus() != n.hwnd {
            SetWindowTextW(n.hwnd,wide(&spec.value).as_ptr());
            n.value.clone_from(&spec.value);
        }
        if !n.visible { ShowWindow(n.hwnd,5); n.visible = true; }
    }
    unsafe fn choose(&mut self, index: usize) {
        let Some(open) = self.dropdown.take() else { return };
        let id = open.id;
        let Some(value) = self.scene.inputs.iter().find(|i| i.id == id)
            .and_then(|i| i.options.get(index)).map(|c|c.id.clone()) else { self.sync(); return };
        let action = match id {
            157 => {
                let Ok(index) = value.parse() else { return };
                Action::Palette(index)
            }
            151 => Action::AudioSource(value.parse().ok()),
            152 => {
                let view = self.ctrl.snapshot();
                let Some(p) = view.outputs.iter().find(|p|p.id==view.selected_output) else { return };
                Action::FixtureType(format!("{}/{}",p.id,p.selected_device), value)
            }
            153 => { self.editor.layer = value.parse().unwrap_or(0); self.sync(); return; }
            154 => Action::SetLayer(self.editor.pad, self.editor.layer, value.parse().ok()),
            155 => Action::LayerTarget(self.editor.pad, self.editor.layer, value),
            142 => {
                self.editor.device_page = 0;
                Action::SelectOutput(value)
            }
            143 => Action::SelectFixture(self.ctrl.snapshot().selected_output, value),
            156 => {
                let v = self.ctrl.snapshot();
                let Some(index) = v.scenarios.iter().position(|s| s.id == value) else { return };
                Action::Effect(index)
            }
            140 => {
                let Some(direction) = value
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| crate::engine::WaveDirection::ALL.get(i))
                else {
                    return;
                };
                Action::WaveDirection(*direction)
            }
            120..=122 => Action::SelectEndpoint((id - 120) as usize, value),
            124 => Action::ActiveSource(value.parse().ok()),
            _ => return,
        };
        self.ctrl.action(action);
        self.sync();
    }
    unsafe fn paint(&mut self) {
        let mut ps: Paint = mem::zeroed();
        let dst = BeginPaint(self.hwnd, &mut ps);
        self.paint_into(dst);
        EndPaint(self.hwnd, &ps);
    }
    unsafe fn paint_into(&mut self, dst: Handle) {
        let mut bounds = Rect::default();
        GetClientRect(self.hwnd, &mut bounds);
        let dc = CreateCompatibleDC(dst);
        let bmp = CreateCompatibleBitmap(dst, bounds.w().max(1), bounds.h().max(1));
        if dc == 0 || bmp == 0 {
            if dc != 0 {
                DeleteDC(dc);
            }
            if bmp != 0 {
                DeleteObject(bmp);
            }
            return;
        }
        let old_bmp = SelectObject(dc, bmp);
        SetMapMode(dc, 8);
        SetWindowExtEx(dc, 96, 96, ptr::null_mut());
        SetViewportExtEx(dc, self.dpi, self.dpi, ptr::null_mut());
        SetBkMode(dc, 1);
        let shapes = mem::take(&mut self.scene.shapes);
        for sh in &shapes {
            match sh {
                Shape::Facet(points, tint) => {
                    let brush = CreateSolidBrush(color(*tint));
                    let old_brush = SelectObject(dc, brush);
                    let old_pen = SelectObject(dc, GetStockObject(8));
                    Polygon(dc, points.as_ptr(), points.len() as i32);
                    SelectObject(dc, old_pen);
                    SelectObject(dc, old_brush);
                    DeleteObject(brush);
                }
                Shape::Round(r, radius, c) => {
                    let brush = CreateSolidBrush(color(*c));
                    let old_brush = SelectObject(dc,brush);
                    let old_pen = SelectObject(dc,GetStockObject(8));
                    RoundRect(dc,r.left,r.top,r.right,r.bottom,radius*2,radius*2);
                    SelectObject(dc,old_pen); SelectObject(dc,old_brush); DeleteObject(brush);
                }
                Shape::Stroke(x,y,a,b,width,c) => {
                    let pen=CreatePen(0,*width,color(*c));
                    let old=SelectObject(dc,pen);
                    MoveToEx(dc,*x,*y,ptr::null_mut()); LineTo(dc,*a,*b);
                    SelectObject(dc,old); DeleteObject(pen);
                }
                Shape::Ring(x,y,r,c) => {
                    let pen=CreatePen(0,2,color(*c));
                    let old=SelectObject(dc,pen);
                    let brush=SelectObject(dc,GetStockObject(5));
                    Ellipse(dc,x-r,y-r,x+r+1,y+r+1);
                    SelectObject(dc,brush); SelectObject(dc,old); DeleteObject(pen);
                }
                Shape::Fill(r, c) => {
                    let brush = CreateSolidBrush(color(*c));
                    FillRect(dc, r, brush);
                    DeleteObject(brush);
                }
                Shape::Line(x, y, a, b, c) => {
                    let pen = CreatePen(0, 1, color(*c));
                    let old = SelectObject(dc, pen);
                    MoveToEx(dc, *x, *y, ptr::null_mut());
                    LineTo(dc, *a, *b);
                    SelectObject(dc, old);
                    DeleteObject(pen);
                }
                Shape::Dot(x, y, r, c) => {
                    let pen = CreatePen(0, 1, color(*c));
                    let brush = CreateSolidBrush(color(*c));
                    let op = SelectObject(dc, pen);
                    let ob = SelectObject(dc, brush);
                    Ellipse(dc, x - r, y - r, x + r + 1, y + r + 1);
                    SelectObject(dc, op);
                    SelectObject(dc, ob);
                    DeleteObject(pen);
                    DeleteObject(brush);
                }
                Shape::SpotOutline(r, clip) => {
                    let saved = SaveDC(dc);
                    if saved != 0 {
                        IntersectClipRect(dc, clip.left, clip.top, clip.right, clip.bottom);
                        let pen = CreatePen(0, 1, color(layout::ACCENT));
                        SelectObject(dc, pen);
                        SelectObject(dc, GetStockObject(5)); // HOLLOW_BRUSH
                        Ellipse(dc, r.left, r.top, r.right, r.bottom);
                        RestoreDC(dc, saved);
                        DeleteObject(pen);
                    }
                }
                Shape::Text(r, label, size, weight, c, flags, face) => {
                    let mut bounds = *r;
                    let chars = wide(label);
                    let old = SelectObject(dc, self.font(*size, *weight,*face));
                    SetTextColor(dc, color(*c));
                    DrawTextW(
                        dc,
                        chars.as_ptr(),
                        (chars.len() - 1) as i32,
                        &mut bounds,
                        *flags,
                    );
                    SelectObject(dc, old);
                }
            }
        }
        self.scene.shapes = shapes;
        SetMapMode(dc, 1);
        BitBlt(dst, 0, 0, bounds.w(), bounds.h(), dc, 0, 0, 0xcc0020);
        SelectObject(dc, old_bmp);
        DeleteObject(bmp);
        DeleteDC(dc);
    }
    unsafe fn goto(&mut self, page: usize) {
        self.cancel_capture();
        self.release();
        self.update_spot(None, false);
        if self.page == 0 { self.ctrl.action(Action::ClosePluginSetup); }
        self.dropdown = None;
        self.editor.nav.enter(self.page, page);
        self.page = page;
        if page == 0 { self.ctrl.action(Action::OpenPluginSetup); self.editor.setup_first = 0; }
        self.tab_started = None;
        self.focus = None;
        if page == layout::TABLEAUX && !self.ctrl.snapshot().setup_done {
            self.ctrl.action(Action::FinishSetup);
        }
        self.sync();
    }
    unsafe fn execute(&mut self, action: Click, x: i32, y: i32, keyboard: bool) {
        if !matches!(action, Click::Capture(_)) { self.cancel_capture(); }
        match action {
            Click::Capture(cmd) => {
                self.editor.pending_chord = None;
                self.editor.capture = Some(cmd);
                self.ctrl.action(Action::CaptureKeys(true));
            }
            Click::ShortcutGroup(group) => self.editor.shortcut_group = group,
            Click::FixedListPage(page) => self.editor.fixed_page = page,
            Click::DeviceListPage(page) => self.editor.device_page = page,
            Click::Dropdown(id) => {
                self.dropdown = self.scene.inputs.iter().find(|i| i.id == id).map(layout::Dropdown::open);
                self.focus = self.scene.hits.iter().position(|(_,c)| matches!(c,Click::Dropdown(i) if *i==id));
            }
            Click::Page(p) if p != self.page => self.goto(p),
            Click::Plugin(c) => {
                let mut command = c.command;
                if c.system_panel.as_deref() == Some("wifi") {
                    ShellExecuteW(self.hwnd, wide("open").as_ptr(),wide("ms-settings:network-wifi").as_ptr(), ptr::null(),ptr::null(),1);
                    return;
                }
                if let Some(key) = c.text_key {
                    if let Some(n) = self.native.get(&100) {
                        let mut text = [0u16; 65];
                        let len = GetWindowTextW(n.hwnd, text.as_mut_ptr(), 65);
                        let Some(fields) = command.as_object_mut() else { return };
                        fields.insert(key,String::from_utf16_lossy(&text[..len as usize]).trim().into());
                    }
                }
                self.ctrl.action(Action::PluginCommand(command,c.changes_inventory));
            }
            Click::ScrollSetup(delta) => {
                self.editor.setup_first = self.editor.setup_first.saturating_add_signed(delta);
                if let Some(page) = self.ctrl.snapshot().setup_content {
                    self.editor.setup_first = self.editor.setup_first.min(page.controls.len().saturating_sub(1));
                }
            }
            Click::Import => {
                let mut buffer = vec![0u16; 32768];
                let filter = wide("Lightshow (*.lightshow)\0*.lightshow\0");
                let mut dialog: OpenFile = mem::zeroed();
                dialog.size = mem::size_of::<OpenFile>() as u32;
                dialog.owner = self.hwnd;
                dialog.filter = filter.as_ptr();
                dialog.file = buffer.as_mut_ptr();
                dialog.max_file = buffer.len() as u32;
                dialog.flags = 0x1808; // existing path and file, preserve current directory
                if GetOpenFileNameW(&mut dialog) != 0 {
                    use std::os::windows::ffi::OsStringExt;
                    let end = buffer.iter().position(|c|*c == 0).unwrap_or(buffer.len());
                    self.ctrl.action(Action::ImportEffect(std::ffi::OsString::from_wide(&buffer[..end]).into()));
                }
            }
            Click::PickTableau => self.cue_menu(),
            Click::ScrollCues(delta) => self.editor.first = self.editor.first.saturating_add_signed(delta),
            Click::EditPad(pad) => { self.editor.pad = pad; self.editor.layer = 0; }
            Click::Tableau(i) => {
                if keyboard { self.ctrl.action(Action::SelectTableau(i)); }
                else { self.drag = Some(Drag::Tableau(i)); SetCapture(self.hwnd); }
            }
            Click::Options => self.options = !self.options,
            Click::Pad(slot) => {
                if self.ctrl.snapshot().pads[slot].is_some() {
                    self.ctrl.action(Action::PlayPad(slot));
                } else {
                    self.effect_menu(Some(slot), None);
                }
            }
            Click::Library => self.effect_menu(None, None),
            Click::ScreenRegion => {
                if self.picker.is_none() {
                    self.picker = region::Picker::open(self.hwnd);
                }
            }
            Click::Send(a) => {
                let simulated = matches!(a, Action::Simulate);
                self.ctrl.action(a);
                if simulated {
                    self.editor.device_page = 0;
                    self.goto(5);
                }
            }
            Click::Color { rotation_background } => {
                let mut dialog: Choose = mem::zeroed();
                dialog.size = mem::size_of::<Choose>() as u32;
                dialog.owner = self.hwnd;
                dialog.custom = self.custom_colors.as_mut_ptr();
                dialog.flags = 3;
                let view = self.ctrl.snapshot();
                dialog.color = color(if rotation_background {
                    view.rotation_background
                } else {
                    view.chosen
                });
                if ChooseColorW(&mut dialog) != 0 {
                    let c = dialog.color.to_le_bytes();
                    let rgb = [c[0], c[1], c[2]];
                    self.ctrl.action(if rotation_background {
                        Action::RotationBackground(rgb)
                    } else {
                        Action::Chosen(rgb)
                    });
                }
            }
            Click::Drop(i) => {
                self.ctrl.action(Action::Drop(i, true));
                if keyboard {
                    self.keyboard_drop = Some(i)
                } else {
                    self.drag = Some(Drag::Drop(i));
                    SetCapture(self.hwnd);
                }
            }
            Click::Lamp(id) if !keyboard => {
                if let Some((output,local)) = id.split_once('/') {
                    self.ctrl.action(Action::SelectFixture(output.to_owned(), local.to_owned()));
                }
                if let (Some(r), Some(l)) = (
                    self.scene.map,
                    self.ctrl.snapshot().lamps.into_iter().find(|l| l.id == id),
                ) {
                    let dx = l.x - (x - r.left) as f32 / r.w() as f32;
                    let dy = l.y - (y - r.top) as f32 / r.h() as f32;
                    self.drag = Some(Drag::Lamp(id, dx, dy));
                    SetCapture(self.hwnd);
                }
            }
            Click::Slider(control) if !keyboard => {
                self.drag = Some(Drag::Slider(control));
                SetCapture(self.hwnd);
                self.drag_to(x, y);
            }
            _ => {}
        }
        self.sync();
    }
    fn drag_to(&mut self, x: i32, y: i32) {
        match &self.drag {
            Some(Drag::Slider(control)) => {
                if let Some((r, _)) = self.scene.hits.iter().find(
                    |(_, hit)| matches!(hit, Click::Slider(slider) if slider == control),
                ) {
                    let track = match control {
                        Slider::AmbientMin | Slider::AmbientMax => {
                            self.scene.ambient_range.as_ref().unwrap_or(r)
                        }
                        _ => r,
                    };
                    let value = ((x - track.left) as f32 / track.w() as f32).clamp(0., 1.);
                    let action = control.action(value, &self.ctrl.snapshot());
                    self.ctrl.action(action);
                }
            }
            Some(Drag::Lamp(id, dx, dy)) => {
                if let Some(r) = self.scene.map {
                    self.ctrl.action(Action::MoveLamp(
                        id.clone(),
                        ((x - r.left) as f32 / r.w() as f32 + dx).clamp(0., 1.),
                        ((y - r.top) as f32 / r.h() as f32 + dy).clamp(0., 1.),
                    ));
                }
            }
            _ => {}
        }
    }
    unsafe fn release(&mut self) {
        if let Some(d) = self.drag.take() {
            if let Drag::Drop(i) = d {
                self.ctrl.action(Action::Drop(i, false));
            }
            ReleaseCapture();
        }
        if let Some(i) = self.keyboard_drop.take() {
            self.ctrl.action(Action::Drop(i, false));
        }
    }
    unsafe fn tab(&mut self, back: bool) {
        self.dropdown = None;
        let mut stops: Vec<(i32, i32, Option<usize>, Handle)> = self
            .scene
            .hits
            .iter()
            .enumerate()
            .filter(|(_, (_, c))| !matches!(c, Click::Lamp(_)))
            .map(|(i, (r, _))| (r.top, r.left, Some(i), 0))
            .collect();
        for n in self.native.values().filter(|n| n.visible) {
            stops.push((n.rect.top, n.rect.left, None, n.hwnd));
        }
        stops.sort_by_key(|(y, x, _, _)| (*y, *x));
        if stops.is_empty() {
            return;
        }
        let focus = GetFocus();
        let current = stops.iter().position(|(_, _, i, h)| {
            if focus == self.hwnd {
                self.focus.is_some() && *i == self.focus
            } else {
                *h == focus
            }
        });
        let idx = match (current, back) {
            (None, true) => stops.len() - 1,
            (None, false) => 0,
            (Some(i), true) => (i + stops.len() - 1) % stops.len(),
            (Some(i), false) => (i + 1) % stops.len(),
        };
        let (_, _, i, h) = stops[idx];
        self.focus = i;
        SetFocus(if h == 0 { self.hwnd } else { h });
        self.sync();
    }
    unsafe fn client_cursor(&self) -> Option<(i32, i32)> {
        if GetForegroundWindow() != self.hwnd || self.picker.is_some() {
            return None;
        }
        let mut pt = Point::default();
        if GetCursorPos(&mut pt) == 0 || ScreenToClient(self.hwnd, &mut pt) == 0 {
            return None;
        }
        Some((ratio(pt.x, self.dpi, 96), ratio(pt.y, self.dpi, 96)))
    }

    fn spot_at(&self, x: i32, y: i32) -> Option<(f32, f32, f32)> {
        let r = self.scene.map.filter(|r| self.scene.manual_spot && r.has(x, y))?;
        Some(((x - r.left) as f32 / r.w() as f32,
              (y - r.top) as f32 / r.h() as f32,
              r.w() as f32 / r.h() as f32))
    }

    fn update_spot(&mut self, point: Option<(f32, f32, f32)>, isolated: bool) {
        if self.spot_point != point || self.spot_isolated != isolated {
            self.spot_point = point;
            self.spot_isolated = isolated;
            self.ctrl.action(Action::PointSpot(point, isolated));
        }
    }

    unsafe fn pad_context_menu(&mut self, mut point: Point) -> bool {
        let hit = if point.x == -1 && point.y == -1 {
            self.focus.and_then(|i| self.scene.hits.get(i))
        } else {
            let mut client = point;
            if ScreenToClient(self.hwnd, &mut client) == 0 {
                return false;
            }
            let x = ratio(client.x, self.dpi, 96);
            let y = ratio(client.y, self.dpi, 96);
            self.scene.hits.iter().rev().find(|(r, _)| r.has(x, y))
        };
        let Some((rect, Click::Pad(slot))) = hit else { return false };
        if point.x == -1 && point.y == -1 {
            point.x = ratio(rect.left, 96, self.dpi);
            point.y = ratio(rect.bottom, 96, self.dpi);
            if ClientToScreen(self.hwnd, &mut point) == 0 {
                return false;
            }
        }
        self.effect_menu(Some(*slot), Some(point));
        true
    }

    unsafe fn cue_menu(&mut self) {
        self.tab_started = None;
        let view = self.ctrl.snapshot();
        let menu = CreatePopupMenu();
        if menu == 0 { return; }
        for (i, name) in view.tableaux.iter().enumerate() {
            AppendMenuW(menu, if i == view.current { 8 } else { 0 }, i+1,
                wide(&format!("{}   {}", i+1, name.replace('&',"&&"))).as_ptr());
        }
        let Some((r, _)) = self.scene.hits.iter().find(|(_, click)| matches!(click, Click::PickTableau)) else {
            DestroyMenu(menu);
            return;
        };
        let mut at = Point { x: ratio(r.left,96,self.dpi), y: ratio(r.bottom,96,self.dpi) };
        ClientToScreen(self.hwnd,&mut at);
        let command = TrackPopupMenu(menu,0x182,at.x,at.y,0,self.hwnd,ptr::null());
        DestroyMenu(menu);
        if command > 0 { self.ctrl.action(Action::SelectTableau(command as usize-1)); }
    }

    fn cancel_capture(&mut self) {
        self.editor.pending_chord = None;
        if self.editor.capture.take().is_some() { self.ctrl.action(Action::CaptureKeys(false)); }
    }

    unsafe fn spot_isolation(view: &crate::ui_model::View) -> bool {
        let Some(binding) = view.binding(crate::shortcuts::Command::SpotIsolate) else { return false };
        let mods = u8::from(GetAsyncKeyState(0x12) < 0)
            | (u8::from(GetAsyncKeyState(0x11) < 0) << 1)
            | (u8::from(GetAsyncKeyState(0x10) < 0 && binding.key != 16) << 2)
            | (u8::from(GetAsyncKeyState(0x5b) < 0 || GetAsyncKeyState(0x5c) < 0) << 3);
        GetAsyncKeyState(binding.key.into()) < 0 && mods == binding.mods
    }

    unsafe fn shortcut_key(&mut self, key: u8, down: bool, repeat: bool) -> bool {
        use crate::shortcuts::{Chord, Command};
        let mods = u8::from(GetKeyState(0x12) < 0)
            | (u8::from(GetKeyState(0x11) < 0) << 1)
            | (u8::from(GetKeyState(0x10) < 0) << 2)
            | (u8::from(GetKeyState(0x5b) < 0 || GetKeyState(0x5c) < 0) << 3);
        let chord = Chord { key, mods };
        if let Some(cmd) = self.editor.capture {
            if let Some(pending) = self.editor.pending_chord {
                if !down && pending.key == key {
                    self.editor.pending_chord = None;
                    self.editor.capture = None;
                    self.ctrl.action(Action::SetShortcut(cmd, Some(pending)));
                    self.sync();
                } else if down && key == 27 {
                    self.cancel_capture();
                    self.sync();
                }
            } else if cmd == Command::SpotIsolate && !down && key == 16 && mods == 0 {
                self.editor.capture = None;
                self.ctrl.action(Action::SetShortcut(cmd, Some(chord)));
                self.sync();
            } else if down && !repeat {
                if key == 27 {
                    self.cancel_capture();
                } else if chord.valid() {
                    self.editor.pending_chord = Some(chord);
                }
                self.sync();
            }
            return true;
        }
        if self.page != 3 || self.dropdown.is_some() { return false; }
        let view = self.ctrl.snapshot();
        for (cmd, binding) in view.shortcuts {
            let Some(binding) = binding else { continue };
            if cmd.global() { continue; }
            if cmd == Command::NextCue && !down && self.tab_started.is_some() && binding.key == key {
                self.show_tab(false, false);
                return true;
            }
            if binding != chord { continue; }
            if cmd == Command::NextCue {
                self.show_tab(down, repeat);
            } else if down && (!repeat || cmd.repeats()) {
                if cmd == Command::CueList { self.cue_menu(); }
                else { self.ctrl.action(Action::TriggerShortcut(cmd)); }
            }
            return true;
        }
        false
    }

    unsafe fn show_tab(&mut self, down: bool, repeat: bool) {
        if down {
            if !repeat { self.tab_started = Some(std::time::Instant::now()); }
        } else if let Some(start) = self.tab_started.take() {
            if start.elapsed().as_millis() >= 350 { self.cue_menu(); }
            else { self.ctrl.action(Action::NextTableau); }
        }
    }

    unsafe fn effect_menu(&mut self, slot: Option<usize>, anchor: Option<Point>) {
        const CLEAR: i32 = 10;
        const FIRST_EFFECT: i32 = 100;
        let view = self.ctrl.snapshot();
        let menu = CreatePopupMenu();
        if menu == 0 { return; }
        if let Some(slot) = slot {
            AppendMenuW(menu, 1, 0, wide(&tr_format!("Assign to pad {}", "Affecter au pavé {}", slot + 1)).as_ptr());
        } else {
            AppendMenuW(menu, 1, 0, wide(tr!("Right-click a pad to assign it", "Clic droit sur un pavé pour l’affecter")).as_ptr());
        }
        AppendMenuW(menu, 0x800, 0, ptr::null());
        for (index, scenario) in view.scenarios.iter().enumerate() {
            let checked = slot.map_or(index == view.effect, |slot| view.pads[slot] == Some(index));
            let label = scenario.display_name().replace('&', "&&");
            AppendMenuW(menu, if checked { 8 } else { 0 }, FIRST_EFFECT as usize + index,
                wide(&label).as_ptr());
        }
        if !view.library_errors.is_empty() {
            AppendMenuW(menu, 0x800, 0, ptr::null());
            for error in &view.library_errors {
                AppendMenuW(menu, 1, 0, wide(&error.replace('&', "&&")).as_ptr());
            }
        }
        if let Some(slot) = slot {
            AppendMenuW(menu, 0x800, 0, ptr::null());
            AppendMenuW(menu, 0, CLEAR as usize, wide(tr!("Clear this pad", "Libérer ce pavé")).as_ptr());
            if view.pads[slot].is_some() {
                let destinations = CreatePopupMenu();
                if destinations != 0 {
                    for (i, pad) in view.pads.into_iter().enumerate().filter(|(i, _)| *i != slot) {
                        let label = pad.map_or(tr!("Unassigned", "Libre"), |index| view.effect_label(index)).replace('&', "&&");
                        AppendMenuW(destinations, 0, i + 1, wide(&format!("{} · {label}", i + 1)).as_ptr());
                    }
                    if AppendMenuW(menu, 0x10, destinations as usize, wide(tr!("Move to…", "Déplacer vers…")).as_ptr()) == 0 {
                        DestroyMenu(destinations);
                    }
                }
            }
        }
        let mut pt = anchor.unwrap_or_default();
        let command = if anchor.is_some() || GetCursorPos(&mut pt) != 0 {
            TrackPopupMenu(menu, 0x182, pt.x, pt.y, 0, self.hwnd, ptr::null())
        } else { 0 };
        DestroyMenu(menu);
        match (slot, command) {
            (Some(slot), 1..=9) => self.ctrl.action(Action::SwapPads(slot, command as usize - 1)),
            (Some(slot), CLEAR) => self.ctrl.action(Action::AssignPad(slot, None)),
            (Some(slot), FIRST_EFFECT..) => self.ctrl.action(Action::AssignPad(slot, Some((command - FIRST_EFFECT) as usize))),
            (None, FIRST_EFFECT..) => self.ctrl.action(Action::Effect((command - FIRST_EFFECT) as usize)),
            _ => return,
        }
        self.sync();
    }
    unsafe fn message(&mut self, m: u32, w: usize, l: isize) -> Option<isize> {
        let x = ratio((l as u16 as i16) as i32, self.dpi, 96);
        let y = ratio(((l >> 16) as u16 as i16) as i32, self.dpi, 96);
        match m {
            0x111 if w as u16 == 150 && w >> 16 == 0x300 => { // EN_CHANGE
                if let Some(n) = self.native.get_mut(&150).filter(|n| n.hwnd == l && n.visible) {
                    let mut text = [0u16; 65];
                    let len = GetWindowTextW(n.hwnd, text.as_mut_ptr(), 65);
                    n.value = String::from_utf16_lossy(&text[..len as usize]);
                    self.ctrl.action(Action::RenameTableau(n.value.clone()));
                }
            }
            0x0047 => {
                // Let DefWindowProc dispatch WM_SIZE and WM_MOVE.
                if let Some(state) = window_state::WindowState::capture(self.hwnd) {
                    self.last_window_state = Some(state);
                }
                return None;
            }
            0x0010 | 0x0016 => {
                if m == 0x0010 || w != 0 {
                    if let Some(state) = window_state::WindowState::capture(self.hwnd)
                        .or(self.last_window_state)
                    {
                        if let Err(error) = state.save() {
                            eprintln!("Lightshow: window placement: {error}");
                        }
                    }
                }
                return None;
            }
            0x24 => {
                let limits = &mut *(l as *mut Limits);
                limits.min.x = 775;
                limits.min.y = 570;
            }
            0x1c if w == 0 => { self.cancel_capture(); self.tab_started = None; self.dropdown = None; self.sync(); }
            0x113 => {
                if self.page == 3 && self.tab_started.is_some_and(|t|t.elapsed().as_millis() >= 350) {
                    self.cue_menu();
                    self.tab_started = None;
                }
                if let Some(result) = self.picker.as_ref().and_then(region::Picker::result) {
                    self.picker = None;
                    if let Some(region) = result {
                        self.ctrl.action(Action::ScreenRegion(region));
                    }
                }
                self.sync();
            }
            0x05 => self.sync(),
            0x02e0 => {
                self.dpi = w as u16 as i32;
                let rect = *(l as *const Rect);
                SetWindowPos(self.hwnd, 0, rect.left, rect.top, rect.w(), rect.h(), 0x14);
                self.sync();
            }
            0x133 | 0x134 | 0x138 => {
                SetTextColor(w as Handle,color(layout::INK));
                SetBkColor(w as Handle,color(layout::PANEL));
                return Some(self.input_background);
            }
            0x14 => return Some(1),
            0x0f => self.paint(),
            0x318 => self.paint_into(w as Handle), // WM_PRINTCLIENT
            0x201 if self.dropdown.is_some() => {
                let row = self.dropdown.as_ref().and_then(|d| d.row_at(x,y));
                if let Some(index) = row { self.choose(index); }
                else { self.dropdown = None; self.sync(); }
            }
            0x100 if self.dropdown.is_some() => {
                let open = self.dropdown.as_mut().unwrap();
                let len = self.scene.inputs.iter().find(|i| i.id == open.id).map_or(0,|i| i.options.len());
                match w {
                    13 | 32 if l & (1<<30) == 0 => { let i = open.active; self.choose(i); }
                    27 => self.dropdown = None,
                    38 => open.active = open.active.saturating_sub(1),
                    40 => open.active = (open.active+1).min(len.saturating_sub(1)),
                    36 => open.active = 0,
                    35 => open.active = len.saturating_sub(1),
                    _ => {}
                }
                self.sync();
            }
            0x100 if w == 27 && self.page == 3 && self.options => {
                self.options = false;
                self.sync();
            }
            0x20a if self.dropdown.is_some() => {
                let open = self.dropdown.as_mut().unwrap();
                let steps = (w >> 16) as i16 as isize / 120;
                open.active = open.active.saturating_add_signed(-steps);
                self.sync();
            }
            0x201 => {
                if let Some(n) = self.native.values().find(|n| n.visible && n.rect.has(x, y)) {
                    let edit = n.hwnd;
                    self.focus = None;
                    SetFocus(edit);
                    self.sync();
                    return Some(0);
                }
                SetFocus(self.hwnd);
                self.focus = None;
                let hit = self
                    .scene
                    .hits
                    .iter()
                    .rev()
                    .find(|(r, _)| r.has(x, y))
                    .cloned();
                if let Some((r, a)) = hit {
                    self.clicked = Some((self.page, r, std::time::Instant::now()));
                    self.execute(a, x, y, false);
                }
            }
            0x200 => {
                if self.drag.is_some() {
                    self.drag_to(x, y);
                    self.sync();
                }
            }
            0x007b if w as Handle == self.hwnd => { // WM_CONTEXTMENU
                let point = Point { x: (l as i16) as i32, y: ((l >> 16) as i16) as i32 };
                if !self.pad_context_menu(point) {
                    return None;
                }
            }
            0x20a => {
                let Some((x, y)) = self.client_cursor() else { return None };
                if self.page == 5 && self.scene.hits.iter().any(|(rect, hit)| {
                    rect.has(x, y) && matches!(hit, Click::DeviceListPage(_) | Click::Send(Action::PatchFixture(..)))
                }) {
                    let up = (w >> 16) as i16 > 0;
                    if let Some(page) = self.scene.hits.iter().find_map(|(_, hit)| match hit {
                        Click::DeviceListPage(index) if (*index < self.editor.device_page) == up => Some(*index),
                        _ => None,
                    }) {
                        self.editor.device_page = page;
                        self.sync();
                    }
                    return Some(0);
                }
                if self.page == 0 {
                    let steps = (w >> 16) as i16 as isize / 120;
                    if let Some(page) = self.ctrl.snapshot().setup_content {
                        let mut bounds = Rect::default();
                        GetClientRect(self.hwnd, &mut bounds);
                        let height = ratio(bounds.h(), self.dpi, 96);
                        let capacity = layout::setup_capacity(height, !page.text_label.is_empty());
                        self.editor.setup_first = self.editor.setup_first.saturating_add_signed(-steps)
                            .min(page.controls.len().saturating_sub(capacity));
                        self.sync();
                    }
                    return Some(0);
                }
                if self.page == layout::TABLEAUX && x < 183 {
                    let steps = (w >> 16) as i16 as isize / 120;
                    self.editor.first = self.editor.first.saturating_add_signed(-steps);
                    self.sync();
                    return Some(0);
                }
                let Some(point) = self.spot_at(x, y) else { return None };
                self.update_spot(Some(point), Self::spot_isolation(&self.ctrl.snapshot()));
                let resize = w & 8 != 0;
                let wheel = &mut self.spot_wheel[usize::from(resize)];
                *wheel += (w >> 16) as i16 as i32;
                let steps = *wheel / 120;
                *wheel %= 120;
                if steps != 0 {
                    self.ctrl.action(Action::SpotWheel(steps, resize));
                }
            }
            0x202 => {
                if let Some(Drag::Tableau(from)) = self.drag {
                    if let Some((_, Click::Tableau(to))) = self.scene.hits.iter().find(|(r,c)|r.has(x,y) && matches!(c,Click::Tableau(_))) {
                        self.ctrl.action(if from == *to { Action::SelectTableau(from) } else { Action::MoveTableau(from,*to) });
                    }
                }
                self.drag_to(x, y);
                self.release();
                self.sync();
            }
            0x215 | 0x1f => {
                self.release();
                self.sync();
            }
            0x08 => {
                self.dropdown = None;
                if let Some(i) = self.keyboard_drop.take() {
                    self.ctrl.action(Action::Drop(i, false));
                }
            }
            0x100 if w == 13 || w == 32 => {
                if l & (1 << 30) == 0 {
                    if let Some((r, a)) = self
                        .focus
                        .and_then(|i| self.scene.hits.get(i))
                        .cloned()
                    {
                        self.clicked = Some((self.page, r, std::time::Instant::now()));
                        self.execute(a, 0, 0, true);
                    }
                }
            }
            0x100 if w == 37 || w == 39 => {
                if let Some((_, Click::Slider(control))) =
                    self.focus.and_then(|i| self.scene.hits.get(i))
                {
                    let view = self.ctrl.snapshot();
                    let value = control.value(&view);
                    let delta = if w == 37 { -0.02 } else { 0.02 };
                    self.ctrl.action(control.action((value + delta).clamp(0., 1.), &view));
                    self.sync();
                }
            }
            0x101 if w == 13 || w == 32 => {
                if let Some(i) = self.keyboard_drop.take() {
                    self.ctrl.action(Action::Drop(i, false));
                    self.sync();
                }
            }
            2 => {
                self.release();
                KillTimer(self.hwnd, TIMER);
                PostQuitMessage(0);
            }
            _ => return None,
        }
        Some(0)
    }
}
impl Drop for App {
    fn drop(&mut self) {
        unsafe { DeleteObject(self.input_background); }
        for (_, font) in self.fonts.drain() {
            unsafe {
                DeleteObject(font);
            }
        }
    }
}
unsafe extern "system" fn proc(hwnd: Handle, m: u32, w: usize, l: isize) -> isize {
    let cell = GetWindowLongPtrW(hwnd, WINDOW_DATA) as *const RefCell<App>;
    if let Some(cell) = cell.as_ref() {
        if let Ok(mut state) = cell.try_borrow_mut() {
            if let Some(v) = state.message(m, w, l) {
                return v;
            }
        }
    }
    DefWindowProcW(hwnd, m, w, l)
}
pub fn run(controller: Box<dyn Controller>) -> Result<(), String> {
    unsafe {
        if SetProcessDpiAwarenessContext(-4) == 0 {
            SetProcessDPIAware();
        }
        let instance = GetModuleHandleW(ptr::null());
        let name = wide("Lightshow.Regie.Native.1");
        let class = Class {
            style: 3,
            proc_: proc,
            cls_extra: 0,
            wnd_extra: 0,
            instance,
            icon: 0,
            cursor: LoadCursorW(0, 32512usize as *const u16),
            background: 0,
            menu: ptr::null(),
            name: name.as_ptr(),
        };
        if RegisterClassW(&class) == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let hwnd = CreateWindowExW(
            0,
            name.as_ptr(),
            wide(tr!("Lightshow — Lighting desk", "Lightshow — Régie lumière")).as_ptr(),
            0xcf0000 | 0x02000000,
            i32::MIN,
            i32::MIN,
            1160,
            800,
            0,
            0,
            instance,
            ptr::null_mut(),
        );
        if hwnd == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let window_state = window_state::WindowState::load();
        if let Some(state) = window_state {
            state.position_before_show(hwnd);
        }
        let v = controller.snapshot();
        let app = Box::new(RefCell::new(App {
            last_window_state: None,
            ctrl: controller,
            hwnd,
            dpi: GetDpiForWindow(hwnd).max(96) as i32,
            page: if v.setup_done { layout::TABLEAUX } else { 2 },
            editor: Default::default(), animation_start: std::time::Instant::now(), setup_title: String::new(), last_current: usize::MAX, tab_started: None,
            options: false,
            clicked: None,
            spot_point: None,
            spot_isolated: false,
            spot_wheel: [0; 2],
            scene: Scene::default(),
            dropdown: None,
            native: HashMap::new(),
            fonts: HashMap::new(),
            typeface: DeskFont::load(include_bytes!("../assets/fonts/gidole/Gidole-Regular.ttf"),"Gidole"),
            title_face: DeskFont::load(include_bytes!("../assets/fonts/chakra-petch/ChakraPetch-SemiBold.ttf"),"Chakra Petch SemiBold"),
            input_background: CreateSolidBrush(color(layout::PANEL)),
            drag: None,
            keyboard_drop: None,
            focus: None,
            custom_colors: [0x505050; 16],
            picker: None,
        }));
        SetWindowLongPtrW(hwnd, WINDOW_DATA, (&*app as *const RefCell<App>) as isize);
        app.borrow_mut().sync();
        if !window_state.is_some_and(|state| state.show_maximized(hwnd)) {
            ShowWindow(hwnd, 5);
        }
        SetTimer(hwnd, TIMER, 40, 0);
        let mut msg: Message = mem::zeroed();
        loop {
            let got = GetMessageW(&mut msg, 0, 0, 0);
            if got <= 0 {
                if got < 0 {
                    DestroyWindow(hwnd);
                    return Err(std::io::Error::last_os_error().to_string());
                }
                break;
            }
            if matches!(msg.id,0x100|0x101|0x104|0x105) && app.borrow().picker.is_none()
                && (msg.hwnd == hwnd || IsChild(hwnd,msg.hwnd) != 0) {
                let mut state = app.borrow_mut();
                let down = matches!(msg.id, 0x100 | 0x104);
                let repeat = msg.l & (1 << 30) != 0;
                if state.shortcut_key(msg.w as u8, down, repeat) { continue; }
                if msg.w == 9 && matches!(msg.id, 0x100 | 0x101) {
                    if down { state.tab(GetKeyState(0x10) < 0); }
                    continue;
                }
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        Ok(())
    }
}

#[cfg(test)]
mod font_tests {
    use super::*;
    #[test]
    fn bundled_face_renders_french_labels() {
        verify_face(include_bytes!("../assets/fonts/gidole/Gidole-Regular.ttf"), "Gidole");
        verify_face(include_bytes!("../assets/fonts/chakra-petch/ChakraPetch-SemiBold.ttf"), "Chakra Petch SemiBold");
    }
    fn verify_face(bytes: &'static [u8], family: &'static str) {
        let font = DeskFont::load(bytes,family);
        assert_eq!(font.family(),family);
        unsafe {
            let dc = CreateCompatibleDC(0);
            let face = CreateFontW(-16,0,0,0,400,0,0,0,1,0,0,5,0,wide(font.family()).as_ptr());
            let previous = SelectObject(dc,face);
            let mut name = [0u16; 64];
            GetTextFaceW(dc,name.len() as i32,name.as_mut_ptr());
            let label: Vec<u16> = "Régie · Réglages · Bibliothèque · Cœur · Éclairage".encode_utf16().collect();
            let mut glyphs = vec![0u16; label.len()];
            let count = GetGlyphIndicesW(dc,label.as_ptr(),label.len() as i32,glyphs.as_mut_ptr(),1);
            SelectObject(dc,previous);
            DeleteObject(face);
            DeleteDC(dc);
            assert_eq!(String::from_utf16_lossy(&name).trim_end_matches('\0'),family);
            assert_eq!(count as usize,label.len());
            assert!(!glyphs.contains(&0xffff));
        }
    }
}
