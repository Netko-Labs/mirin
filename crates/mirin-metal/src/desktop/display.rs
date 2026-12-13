//! Logical display coordinates and work areas from the active backend.

use serde::{Deserialize, Serialize};
use sumi::{App, Bounds, DisplayId, Pixels};

use super::wire::{DesktopError, Payload, MAX_ID};

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Display {
    id: u64,
    #[serde(flatten)]
    bounds: Rect,
    work_area: Rect,
    // sumi reports scale on the window, not on PlatformDisplay.
    scale: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Rect {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
}

impl Rect {
    pub(super) fn read(bounds: Bounds<Pixels>) -> Result<Self, DesktopError> {
        let x = f32::from(bounds.origin.x);
        let y = f32::from(bounds.origin.y);
        let width = f32::from(bounds.size.width);
        let height = f32::from(bounds.size.height);
        if ![x, y, width, height].into_iter().all(f32::is_finite) || width <= 0.0 || height <= 0.0 {
            return Err(DesktopError::Unavailable);
        }
        Ok(Self {
            x,
            y,
            width,
            height,
        })
    }
}

pub(super) fn displays(
    cx: &App,
    current: Option<(DisplayId, f32)>,
) -> Result<Payload, DesktopError> {
    let mut displays = Vec::new();
    for display in cx.displays() {
        let id = u64::from(display.id());
        if id > MAX_ID {
            return Err(DesktopError::Unavailable);
        }
        let scale = current
            .filter(|(id, scale)| *id == display.id() && scale.is_finite() && *scale > 0.0)
            .map(|(_, scale)| scale);
        displays.push(Display {
            id,
            bounds: Rect::read(display.bounds())?,
            work_area: Rect::read(display.visible_bounds())?,
            scale,
        });
    }
    Ok(Payload::Displays(displays))
}
