use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, serde::Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x
            && y >= self.y
            && i64::from(x) < i64::from(self.x) + i64::from(self.width)
            && i64::from(y) < i64::from(self.y) + i64::from(self.height)
    }

    pub fn center(self) -> (i32, i32) {
        (self.x + self.width / 2, self.y + self.height / 2)
    }

    pub fn intersection(self, other: Self) -> Option<Self> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = (i64::from(self.x) + i64::from(self.width))
            .min(i64::from(other.x) + i64::from(other.width));
        let bottom = (i64::from(self.y) + i64::from(self.height))
            .min(i64::from(other.y) + i64::from(other.height));
        let width = right - i64::from(x);
        let height = bottom - i64::from(y);
        (width > 0 && height > 0).then_some(Self {
            x,
            y,
            width: width as i32,
            height: height as i32,
        })
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorInfo {
    pub id: isize,
    pub name: String,
    pub primary: bool,
    /// Full monitor bounds in physical pixels (virtual-screen coordinates).
    pub bounds: Rect,
    /// Bounds minus taskbar/app bars.
    pub work_area: Rect,
    /// Effective DPI scale (1.0 = 96 DPI).
    pub scale: f64,
}

/// How the foreground window relates to the island's monitor.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ForegroundShape {
    /// Covers the whole island monitor (games, video, presentations).
    pub fullscreen: bool,
    /// Touches the top of the work area under the island (maximised or
    /// snapped windows whose title bar sits where the island hangs).
    pub top_covered: bool,
}
