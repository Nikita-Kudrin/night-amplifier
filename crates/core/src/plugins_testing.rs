//! Plugin fakes for other crates' tests (session's, the server's, Pro's), under the
//! `test-support` feature like `camera::testing`.

use std::sync::Arc;

use crate::background::{BackgroundConfig, BackgroundModel, BackgroundPlugin};
use crate::error::Result;
use crate::frame::Frame;

/// A background plugin whose model is a plane, so a test can say what it subtracts without
/// a sky to fit: `level + slope_x * x / width + slope_y * y / height` over the fitted
/// image (so a binned frame reads the same sky), which a window reads at its own offset.
#[derive(Debug, Clone)]
pub struct FakeBackground {
    pub level: f32,
    pub slope_x: f32,
    pub slope_y: f32,
}

impl FakeBackground {
    /// A flat background of `level`.
    pub fn flat(level: f32) -> Self {
        Self { level, slope_x: 0.0, slope_y: 0.0 }
    }

    /// A plane rising by `slope_x` across the image and `slope_y` down it.
    pub fn sloped(level: f32, slope_x: f32, slope_y: f32) -> Self {
        Self { level, slope_x, slope_y }
    }

    /// The plane this plugin fits, as a model over a `width x height` image.
    pub fn model(&self, width: usize, height: usize, channels: usize) -> PlaneModel {
        PlaneModel {
            plane: self.clone(),
            image: (width, height),
            channels,
            window: Window { x: 0, y: 0, width, height, row_step: 1 },
        }
    }
}

impl BackgroundPlugin for FakeBackground {
    fn estimate(&self, frame: &Frame, _: &BackgroundConfig) -> Result<Box<dyn BackgroundModel>> {
        Ok(Box::new(self.model(frame.width(), frame.height(), frame.channels())))
    }
}

/// A plane over an image, read through a window as Pro's model is.
#[derive(Debug, Clone)]
pub struct PlaneModel {
    plane: FakeBackground,
    image: (usize, usize),
    channels: usize,
    window: Window,
}

#[derive(Debug, Clone, Copy)]
struct Window {
    x: isize,
    y: isize,
    width: usize,
    height: usize,
    row_step: usize,
}

/// How far past its image, as a share of the side, a window may reach (Pro's model: 3.5 %).
const MAX_WINDOW_REACH: f32 = 0.035;

impl PlaneModel {
    pub fn shared(self) -> Arc<dyn BackgroundModel> {
        Arc::new(self)
    }

    fn at(&self, x: isize, y: isize) -> f32 {
        let along = |v: isize, side: usize| v.clamp(0, side as isize - 1) as f32 / side as f32;
        self.plane.level + self.plane.slope_x * along(x, self.image.0) + self.plane.slope_y * along(y, self.image.1)
    }
}

impl BackgroundModel for PlaneModel {
    fn subtract_from(&self, frame: &mut Frame) {
        let w = self.window;
        if frame.width() != w.width || frame.height() != w.height || frame.channels() != self.channels {
            tracing::warn!("Background model does not match the frame; skipping subtraction");
            return;
        }
        for c in 0..self.channels {
            let plane = frame.channel_data_mut(c);
            for y in 0..w.height {
                for x in 0..w.width {
                    let value = self.at(w.x + x as isize, w.y + (y * w.row_step) as isize);
                    plane[y * w.width + x] = (plane[y * w.width + x] - value).max(0.0);
                }
            }
        }
    }

    fn windowed(&self, x: isize, y: isize, width: usize, height: usize) -> Option<Box<dyn BackgroundModel>> {
        let step = self.window.row_step;
        let window = Window { x: self.window.x + x, y: self.window.y + y * step as isize, width, height, row_step: step };
        let reach = |start: isize, len: usize, side: usize| {
            let past = (-start).max(0).max(start + len as isize - side as isize);
            past as f32 <= MAX_WINDOW_REACH * side as f32
        };
        let rows = height.saturating_sub(1) * step + 1;
        let fits = width > 0 && height > 0 && reach(window.x, width, self.image.0) && reach(window.y, rows, self.image.1);
        fits.then(|| Box::new(Self { window, ..self.clone() }) as Box<dyn BackgroundModel>)
    }

    fn every_nth_row(&self, step: usize) -> Box<dyn BackgroundModel> {
        let step = step.max(1);
        let window = Window { height: self.window.height.div_ceil(step), row_step: self.window.row_step * step, ..self.window };
        Box::new(Self { window, ..self.clone() })
    }
}
