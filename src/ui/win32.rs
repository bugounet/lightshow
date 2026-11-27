use std::ffi::c_void;

pub type Handle = isize;
pub type Proc = unsafe extern "system" fn(Handle, u32, usize, isize) -> isize;
#[repr(C)]
#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}
impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        }
    }
    pub fn from_edges([left,top,right,bottom]:[i32;4])->Self { Self {left,top,right,bottom} }
    pub fn w(self) -> i32 {
        self.right - self.left
    }
    pub fn h(self) -> i32 {
        self.bottom - self.top
    }
    pub fn has(self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}
#[repr(C)]
#[derive(Default)]
pub struct WindowPlacement {
    pub length: u32,
    pub flags: u32,
    pub show_cmd: u32,
    pub min_position: Point,
    pub max_position: Point,
    pub normal_position: Rect,
}
#[repr(C)]
pub struct Limits {
    pub reserved: Point,
    pub max_size: Point,
    pub max_position: Point,
    pub min: Point,
    pub max: Point,
}
#[repr(C)]
pub struct Class {
    pub style: u32,
    pub proc_: Proc,
    pub cls_extra: i32,
    pub wnd_extra: i32,
    pub instance: Handle,
    pub icon: Handle,
    pub cursor: Handle,
    pub background: Handle,
    pub menu: *const u16,
    pub name: *const u16,
}
#[repr(C)]
pub struct Message {
    pub hwnd: Handle,
    pub id: u32,
    pub w: usize,
    pub l: isize,
    pub time: u32,
    pub point: Point,
    pub private: u32,
}
#[repr(C)]
pub struct Paint {
    pub dc: Handle,
    pub erase: i32,
    pub area: Rect,
    pub restore: i32,
    pub update: i32,
    pub private: [u8; 32],
}
#[repr(C)]
pub struct Choose {
    pub size: u32,
    pub owner: Handle,
    pub instance: Handle,
    pub color: u32,
    pub custom: *mut u32,
    pub flags: u32,
    pub data: isize,
    pub hook: usize,
    pub template: *const u16,
}

#[link(name = "user32")]
extern "system" {
    pub fn RegisterClassW(c: *const Class) -> u16;
    pub fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Handle,
        menu: Handle,
        inst: Handle,
        param: *mut c_void,
    ) -> Handle;
    pub fn DefWindowProcW(h: Handle, m: u32, w: usize, l: isize) -> isize;
    pub fn SetWindowLongPtrW(h: Handle, i: i32, v: isize) -> isize;
    pub fn GetWindowLongPtrW(h: Handle, i: i32) -> isize;
    pub fn LoadCursorW(inst: Handle, id: *const u16) -> Handle;
    pub fn ShowWindow(h: Handle, cmd: i32) -> i32;
    pub fn SetForegroundWindow(h: Handle) -> i32;
    pub fn SetLayeredWindowAttributes(h: Handle, key: u32, alpha: u8, flags: u32) -> i32;
    pub fn GetSystemMetrics(index: i32) -> i32;
    pub fn GetForegroundWindow() -> Handle;
    pub fn GetAsyncKeyState(vk: i32) -> i16;
    pub fn CreatePopupMenu() -> Handle;
    pub fn DestroyMenu(menu: Handle) -> i32;
    pub fn AppendMenuW(menu: Handle, flags: u32, id: usize, text: *const u16) -> i32;
    pub fn TrackPopupMenu(menu: Handle, flags: u32, x: i32, y: i32, reserved: i32, owner: Handle, rect: *const Rect) -> i32;
    pub fn GetCursorPos(point: *mut Point) -> i32;
    pub fn GetDC(h: Handle) -> Handle;
    pub fn ReleaseDC(h: Handle, dc: Handle) -> i32;
    pub fn SetProcessDpiAwarenessContext(context: Handle) -> i32;
    pub fn GetClientRect(h: Handle, r: *mut Rect) -> i32;
    pub fn GetWindowRect(h: Handle, r: *mut Rect) -> i32;
    pub fn GetWindowPlacement(h: Handle, placement: *mut WindowPlacement) -> i32;
    pub fn SetWindowPlacement(h: Handle, placement: *const WindowPlacement) -> i32;
    pub fn MonitorFromRect(rect: *const Rect, flags: u32) -> Handle;
    pub fn IsWindowVisible(h: Handle) -> i32;
    pub fn ScreenToClient(h: Handle, point: *mut Point) -> i32;
    pub fn ClientToScreen(h: Handle, point: *mut Point) -> i32;
    pub fn SetTimer(h: Handle, id: usize, ms: u32, callback: usize) -> usize;
    pub fn KillTimer(h: Handle, id: usize) -> i32;
    pub fn PostQuitMessage(code: i32);
    pub fn GetMessageW(msg: *mut Message, h: Handle, min: u32, max: u32) -> i32;
    pub fn TranslateMessage(msg: *const Message) -> i32;
    pub fn DispatchMessageW(msg: *const Message) -> isize;
    pub fn BeginPaint(h: Handle, paint: *mut Paint) -> Handle;
    pub fn EndPaint(h: Handle, paint: *const Paint) -> i32;
    pub fn InvalidateRect(h: Handle, r: *const Rect, erase: i32) -> i32;
    pub fn FillRect(dc: Handle, r: *const Rect, brush: Handle) -> i32;
    pub fn DrawTextW(dc: Handle, s: *const u16, len: i32, r: *mut Rect, flags: u32) -> i32;
    pub fn SetCapture(h: Handle) -> Handle;
    pub fn ReleaseCapture() -> i32;
    pub fn SetFocus(h: Handle) -> Handle;
    pub fn GetFocus() -> Handle;
    pub fn GetKeyState(vk: i32) -> i16;
    pub fn SendMessageW(h: Handle, msg: u32, w: usize, l: isize) -> isize;
    pub fn MoveWindow(h: Handle, x: i32, y: i32, w: i32, height: i32, repaint: i32) -> i32;
    pub fn SetWindowPos(
        h: Handle,
        after: Handle,
        x: i32,
        y: i32,
        w: i32,
        height: i32,
        flags: u32,
    ) -> i32;
    pub fn GetWindowTextW(h: Handle, p: *mut u16, n: i32) -> i32;
    pub fn SetWindowTextW(h: Handle, p: *const u16) -> i32;
    pub fn SetProcessDPIAware() -> i32;
    pub fn GetDpiForWindow(h: Handle) -> u32;
    pub fn DestroyWindow(h: Handle) -> i32;
    pub fn IsChild(parent:Handle, child:Handle)->i32;
    pub fn IsIconic(h: Handle) -> i32;
}
#[link(name = "shell32")]
extern "system" {
    pub fn ShellExecuteW(hwnd:Handle,op:*const u16,file:*const u16,args:*const u16,dir:*const u16,show:i32)->Handle;
}
#[link(name = "kernel32")]
extern "system" {
    pub fn GetModuleHandleW(s: *const u16) -> Handle;
}
#[repr(C)]
pub struct OpenFile {
    pub size: u32, pub owner: Handle, pub instance: Handle,
    pub filter: *const u16, pub custom_filter: *mut u16, pub max_custom: u32, pub filter_index: u32,
    pub file: *mut u16, pub max_file: u32, pub file_title: *mut u16, pub max_title: u32,
    pub initial_dir: *const u16, pub title: *const u16, pub flags: u32, pub offset: u16, pub extension: u16,
    pub default_extension: *const u16, pub data: isize, pub hook: usize, pub template: *const u16,
    pub reserved: *mut c_void, pub reserved_word: u32, pub flags_ex: u32,
}

#[link(name = "comdlg32")]
extern "system" {
    pub fn GetOpenFileNameW(dialog: *mut OpenFile) -> i32;
    pub fn ChooseColorW(c: *mut Choose) -> i32;
}
#[link(name = "gdi32")]
extern "system" {
    pub fn AddFontMemResourceEx(data: *const u8, size: u32, reserved: *mut c_void, count: *mut u32) -> Handle;
    pub fn RemoveFontMemResourceEx(font: Handle) -> i32;
    #[cfg(test)]
    pub fn GetTextFaceW(dc:Handle, count:i32, name:*mut u16)->i32;
    #[cfg(test)]
    pub fn GetGlyphIndicesW(dc:Handle, text:*const u16, count:i32, indices:*mut u16, flags:u32)->u32;
    pub fn CreateCompatibleDC(h: Handle) -> Handle;
    pub fn CreateDIBSection(
        dc: Handle,
        info: *const c_void,
        usage: u32,
        bits: *mut *mut c_void,
        section: Handle,
        offset: u32,
    ) -> Handle;
    pub fn StretchBlt(
        dst: Handle,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        src: Handle,
        sx: i32,
        sy: i32,
        sw: i32,
        sh: i32,
        op: u32,
    ) -> i32;
    pub fn GdiFlush() -> i32;
    pub fn CreateCompatibleBitmap(dc: Handle, w: i32, h: i32) -> Handle;
    pub fn DeleteDC(dc: Handle) -> i32;
    pub fn SaveDC(dc: Handle) -> i32;
    pub fn RestoreDC(dc: Handle, saved: i32) -> i32;
    pub fn IntersectClipRect(dc: Handle, l: i32, t: i32, r: i32, b: i32) -> i32;
    pub fn GetStockObject(index: i32) -> Handle;
    pub fn BitBlt(
        dst: Handle,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        src: Handle,
        sx: i32,
        sy: i32,
        op: u32,
    ) -> i32;
    pub fn SetMapMode(dc: Handle, mode: i32) -> i32;
    pub fn SetWindowExtEx(dc: Handle, x: i32, y: i32, old: *mut Point) -> i32;
    pub fn SetViewportExtEx(dc: Handle, x: i32, y: i32, old: *mut Point) -> i32;
    pub fn SetBkMode(dc: Handle, mode: i32) -> i32;
    pub fn SetBkColor(dc: Handle, color: u32) -> u32;
    pub fn SetTextColor(dc: Handle, color: u32) -> u32;
    pub fn CreateSolidBrush(color: u32) -> Handle;
    pub fn CreatePen(style: i32, width: i32, color: u32) -> Handle;
    pub fn SelectObject(dc: Handle, obj: Handle) -> Handle;
    pub fn DeleteObject(obj: Handle) -> i32;
    pub fn RoundRect(dc:Handle,l:i32,t:i32,r:i32,b:i32,rx:i32,ry:i32)->i32;
    pub fn Ellipse(dc: Handle, l: i32, t: i32, r: i32, b: i32) -> i32;
    pub fn Polygon(dc: Handle, points: *const Point, count: i32) -> i32;
    pub fn MoveToEx(dc: Handle, x: i32, y: i32, old: *mut Point) -> i32;
    pub fn LineTo(dc: Handle, x: i32, y: i32) -> i32;
    pub fn CreateFontW(
        height: i32,
        width: i32,
        escape: i32,
        orient: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strike: u32,
        charset: u32,
        out: u32,
        clip: u32,
        quality: u32,
        pitch: u32,
        name: *const u16,
    ) -> Handle;
}
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
