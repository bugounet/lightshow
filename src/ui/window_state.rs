use super::win32::*;
use serde::{Deserialize, Serialize};
use std::{fs, io, mem, path::PathBuf};

const SHOW_MAXIMIZED: u32 = 3;

#[derive(Clone, Copy, Deserialize, Serialize)]
pub(super) enum WindowState {
    Normal([i32; 4]),
    Maximized {
        normal: [i32; 4],
        max_position: [i32; 2],
    },
}

fn path() -> io::Result<PathBuf> {
    Ok(crate::preferences::path()?.with_file_name("window-v1.json"))
}

fn edges(rect: Rect) -> [i32; 4] {
    [rect.left, rect.top, rect.right, rect.bottom]
}

fn valid_rect([left, top, right, bottom]: [i32; 4]) -> bool {
    right.checked_sub(left).is_some_and(|width| width > 0)
        && bottom.checked_sub(top).is_some_and(|height| height > 0)
}

impl WindowState {
    pub(super) unsafe fn capture(hwnd: Handle) -> Option<Self> {
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return None;
        }
        let mut placement = WindowPlacement {
            length: mem::size_of::<WindowPlacement>() as u32,
            ..Default::default()
        };
        if GetWindowPlacement(hwnd, &mut placement) == 0 {
            return None;
        }
        if placement.show_cmd == SHOW_MAXIMIZED {
            return Some(Self::Maximized {
                normal: edges(placement.normal_position),
                max_position: [placement.max_position.x, placement.max_position.y],
            });
        }

        // Snap layouts can leave the pre-snap rectangle in WINDOWPLACEMENT.
        let mut rect = Rect::default();
        (GetWindowRect(hwnd, &mut rect) != 0).then(|| Self::Normal(edges(rect)))
    }

    pub(super) fn load() -> Option<Self> {
        let state = serde_json::from_slice(&fs::read(path().ok()?).ok()?).ok()?;
        let rect = match state {
            Self::Normal(rect) | Self::Maximized { normal: rect, .. } => rect,
        };
        valid_rect(rect).then_some(state)
    }

    pub(super) fn save(self) -> io::Result<()> {
        let path = path()?;
        fs::create_dir_all(path.parent().unwrap())?;
        let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&temporary, serde_json::to_vec(&self)?)?;
        fs::rename(temporary, path)
    }

    pub(super) unsafe fn position_before_show(self, hwnd: Handle) {
        let Self::Normal(rect) = self else { return };
        let rect = Rect::from_edges(rect);
        if MonitorFromRect(&rect, 0) != 0 {
            SetWindowPos(hwnd, 0, rect.left, rect.top, rect.w(), rect.h(), 0x14);
        }
    }

    pub(super) unsafe fn show_maximized(self, hwnd: Handle) -> bool {
        let Self::Maximized { normal, max_position: [x, y] } = self else {
            return false;
        };
        // Keep maximized placement in Win32 workspace coordinates.
        let placement = WindowPlacement {
            length: mem::size_of::<WindowPlacement>() as u32,
            show_cmd: SHOW_MAXIMIZED,
            max_position: Point { x, y },
            normal_position: Rect::from_edges(normal),
            ..Default::default()
        };
        SetWindowPlacement(hwnd, &placement) != 0
    }
}
