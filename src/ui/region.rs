use super::win32::*;
use std::{mem, ptr, sync::OnceLock};

const DATA: i32 = -21;
const CLASS: &str = "Lightshow.ScreenRegion.1";

#[derive(Default)]
struct Selection {
    start: Option<Point>,
    end: Point,
    result: Option<Option<Rect>>,
}

pub struct Picker {
    window: Handle,
    state: Box<Selection>,
}

impl Picker {
    pub unsafe fn open(owner: Handle) -> Option<Self> {
        static REGISTERED: OnceLock<bool> = OnceLock::new();
        let instance = GetModuleHandleW(ptr::null());
        let name = wide(CLASS);
        if !REGISTERED.get_or_init(|| {
            RegisterClassW(&Class {
                style: 0,
                proc_: window_proc,
                cls_extra: 0,
                wnd_extra: 0,
                instance,
                icon: 0,
                cursor: LoadCursorW(0, 32515usize as *const u16),
                background: 0,
                menu: ptr::null(),
                name: name.as_ptr(),
            }) != 0
        }) {
            return None;
        }
        let window = CreateWindowExW(
            0x80088, // layered, tool window, topmost
            name.as_ptr(),
            ptr::null(),
            0x80000000, // WS_POPUP
            GetSystemMetrics(76),
            GetSystemMetrics(77),
            GetSystemMetrics(78),
            GetSystemMetrics(79),
            owner,
            0,
            instance,
            ptr::null_mut(),
        );
        if window == 0 {
            return None;
        }
        let mut state = Box::<Selection>::default();
        SetWindowLongPtrW(window, DATA, (&mut *state as *mut Selection) as isize);
        SetLayeredWindowAttributes(window, 0, 135, 2);
        ShowWindow(window, 5);
        SetForegroundWindow(window);
        Some(Self { window, state })
    }

    pub fn result(&self) -> Option<Option<Rect>> {
        self.state.result
    }
}

impl Drop for Picker {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.window);
        }
    }
}

unsafe extern "system" fn window_proc(h: Handle, msg: u32, w: usize, l: isize) -> isize {
    let state = GetWindowLongPtrW(h, DATA) as *mut Selection;
    if state.is_null() {
        return DefWindowProcW(h, msg, w, l);
    }
    match msg {
        0x201 => {
            let mut point = Point::default();
            if GetCursorPos(&mut point) != 0 {
                (*state).end = Point {
                    x: point.x,
                    y: point.y,
                };
                (*state).start = Some(point);
                SetCapture(h);
            }
        }
        0x200 if (*state).start.is_some() => {
            GetCursorPos(&mut (*state).end);
            InvalidateRect(h, ptr::null(), 0);
        }
        0x202 if (*state).start.is_some() => {
            GetCursorPos(&mut (*state).end);
            let region = bounds(&*state).filter(|r| r.w() >= 4 && r.h() >= 4);
            (*state).result = Some(region);
            ReleaseCapture();
            ShowWindow(h, 0);
        }
        0x10 | 0x215 | 0x100 if msg != 0x100 || w == 27 => {
            if (*state).result.is_none() {
                (*state).result = Some(None);
                ReleaseCapture();
                ShowWindow(h, 0);
            }
        }
        0x14 => return 1,
        0x0f => {
            let mut paint: Paint = mem::zeroed();
            let dc = BeginPaint(h, &mut paint);
            FillRect(dc, &paint.area, GetStockObject(4));
            if let Some(rect) = bounds(&*state) {
                let mut a = Point {
                    x: rect.left,
                    y: rect.top,
                };
                let mut b = Point {
                    x: rect.right,
                    y: rect.bottom,
                };
                ScreenToClient(h, &mut a);
                ScreenToClient(h, &mut b);
                if b.x > a.x && b.y > a.y {
                    let brush = GetStockObject(0);
                    for edge in [
                        Rect::new(a.x, a.y, b.x - a.x, 3),
                        Rect::new(a.x, b.y - 3, b.x - a.x, 3),
                        Rect::new(a.x, a.y, 3, b.y - a.y),
                        Rect::new(b.x - 3, a.y, 3, b.y - a.y),
                    ] {
                        FillRect(dc, &edge, brush);
                    }
                }
            }
            EndPaint(h, &paint);
        }
        _ => return DefWindowProcW(h, msg, w, l),
    }
    0
}

fn bounds(state: &Selection) -> Option<Rect> {
    let a = state.start.as_ref()?;
    let b = &state.end;
    Some(Rect {
        left: a.x.min(b.x),
        top: a.y.min(b.y),
        right: a.x.max(b.x),
        bottom: a.y.max(b.y),
    })
}
