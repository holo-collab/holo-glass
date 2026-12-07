//! The drawing context: what every piece's draw function is handed.

use crate::motion::Motion;
use crate::palette::Palette;
use crate::screen::Screen;
use crate::theme::Theme;
use holo_glass_draw::batch::Batch;
use holo_glass_platform::render::Renderer;
use holo_glass_platform::Gl;

pub struct Ui<'a> {
    pub gl: &'a Gl,
    pub r: &'a mut Renderer,
    pub batch: &'a mut Batch,
    pub theme: Theme,
    pub screen: Screen,
    pub motion: &'a mut Motion,
}

impl Ui<'_> {
    /// The colours of the look being drawn.
    pub fn pal(&self) -> &'static Palette {
        self.theme.palette()
    }

    /// Pixels per dp.
    pub fn d(&self) -> f32 {
        self.screen.d
    }
}
