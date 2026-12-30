//! JUGGLER user interface: screens, keymap, theme and the application state machine.
//! Everything here draws into an abstract [`grid::Grid`] and knows nothing about windows.

pub mod app;
pub mod backend;
pub mod grid;
pub mod input;
pub mod keymap;
pub mod screen;
pub mod screens;
pub mod testing;
pub mod theme;
pub mod widgets;

pub use app::{App, Effect, Event, Mode};
pub use backend::{GridBackend, MemBackend};
pub use grid::Grid;
pub use input::{Chord, Key, KeyInput, Mods};
pub use keymap::Keymap;
pub use screen::{Env, InlineJobs, Jobs, Post, ThreadJobs};
pub use theme::Theme;
