//! The size of the window the pieces are laid out in. All values in pixels, `d` the density.

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Screen {
    pub w: f32,
    pub h: f32,
    pub d: f32,
    pub top_ins: f32,
    pub bot_ins: f32,
    pub keyboard_h: f32,
}
