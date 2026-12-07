//! Holo Glass: the pieces of Holo Manga's look (Modern and Classic), laid out, drawn and
//! hit-tested from plain values the app passes in. Copied from Holo Manga at cdd0338.

pub mod frame_clock;
pub mod motion;
pub mod palette;
pub mod theme;
pub mod bars;
pub mod controls;
pub mod glass_parts;
pub mod kind;
pub mod lists;
pub mod modal;
pub mod overlays;
pub mod screen;
pub mod ui_parts;
pub mod icons;
pub mod glass;
pub mod text;
pub mod ui;
#[cfg(test)]
pub(crate) mod test_gpu;
#[cfg(test)]
mod glass_screen_tests;
#[cfg(test)]
mod drawing_tests;
#[cfg(test)]
mod board_tests;
#[cfg(any(feature = "samples", test))]
pub mod samples;
#[cfg(test)]
mod measure_tests;
#[cfg(test)]
mod compare_tests;
