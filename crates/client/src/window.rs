//! The game's window, or its place on a page, and what the player does there.
use glam::{UVec2, Vec2};
use winit::event::{ElementState, MouseButton, MouseScrollDelta};
use winit::keyboard::{KeyCode, ModifiersState};
use winit::window::UserAttentionType;

pub enum Event {
    CloseRequested,
    Resized(UVec2),
    CursorMoved(Vec2),
    CursorLeft,
    MouseInput {
        state: ElementState,
        button: MouseButton,
    },
    MouseWheel(MouseScrollDelta),
    PinchGesture(f64),
    Focused(bool),
    ModifiersChanged(ModifiersState),
    Key(Press),
    Occluded(bool),
    RedrawRequested,
}

/// A key pressed or let go.
pub struct Press {
    pub code: Option<KeyCode>,
    pub down: bool,
    pub repeat: bool,
    /// What it types, or in a browser pastes.
    pub text: Option<String>,
    /// It is the key that pastes, with Cmd or Ctrl.
    pub pastes: bool,
}

/// What a key press types; with Cmd or Ctrl held only V does: the clipboard.
pub fn typed(press: &Press, mods: ModifiersState) -> Option<String> {
    if mods.control_key() || mods.super_key() {
        #[cfg(target_arch = "wasm32")]
        return press.text.clone().filter(|_| press.pastes);
        #[cfg(not(target_arch = "wasm32"))]
        return (press.pastes)
            .then(|| arboard::Clipboard::new()?.get_text())?
            .ok();
    }
    // On a Mac, Option writes the letters' other signs: a Turkish keyboard's @. A browser has
    // told them from Alt already.
    if mods.alt_key() && !cfg!(any(target_os = "macos", target_arch = "wasm32")) {
        return None;
    }
    press.text.clone()
}

#[cfg(not(target_arch = "wasm32"))]
mod place {
    use std::sync::Arc;

    use winit::event::WindowEvent;
    use winit::event_loop::ActiveEventLoop;
    use winit::keyboard::{Key, PhysicalKey};
    use winit::window::{CursorIcon, CustomCursor, Fullscreen, Window};

    use super::*;
    use crate::{CursorArt, POINTERS};

    impl Event {
        /// What the game takes of a window's events.
        pub fn of(event: WindowEvent) -> Option<Self> {
            let place = |p: winit::dpi::PhysicalPosition<f64>| Vec2::new(p.x as f32, p.y as f32);
            Some(match event {
                WindowEvent::CloseRequested => Self::CloseRequested,
                WindowEvent::Resized(size) => Self::Resized(UVec2::new(size.width, size.height)),
                WindowEvent::CursorMoved { position, .. } => Self::CursorMoved(place(position)),
                WindowEvent::CursorLeft { .. } => Self::CursorLeft,
                WindowEvent::MouseInput { state, button, .. } => Self::MouseInput { state, button },
                WindowEvent::MouseWheel { delta, .. } => Self::MouseWheel(delta),
                WindowEvent::PinchGesture { delta, .. } => Self::PinchGesture(delta),
                WindowEvent::Focused(on) => Self::Focused(on),
                WindowEvent::ModifiersChanged(mods) => Self::ModifiersChanged(mods.state()),
                WindowEvent::KeyboardInput { event, .. } => Self::Key(Press {
                    code: match event.physical_key {
                        PhysicalKey::Code(code) => Some(code),
                        _ => None,
                    },
                    down: event.state == ElementState::Pressed,
                    repeat: event.repeat,
                    pastes: matches!(&event.logical_key, Key::Character(c) if c.eq_ignore_ascii_case("v")),
                    text: event.text.as_ref().map(ToString::to_string),
                }),
                WindowEvent::Occluded(hidden) => Self::Occluded(hidden),
                WindowEvent::RedrawRequested => Self::RedrawRequested,
                _ => return None,
            })
        }
    }

    pub struct Pane {
        pub window: Arc<Window>,
        cursors: [Vec<CustomCursor>; POINTERS],
    }

    impl Pane {
        pub fn new(
            el: &ActiveEventLoop,
            window: Arc<Window>,
            art: &[Option<CursorArt>; POINTERS],
        ) -> Self {
            let cursors = std::array::from_fn(|kind| {
                let frames = art[kind].iter().flat_map(|art| &art.frames);
                let made = frames.map(|frame| {
                    let src = CustomCursor::from_rgba(
                        frame.image.as_raw().clone(),
                        frame.image.width() as u16,
                        frame.image.height() as u16,
                        frame.hotspot[0],
                        frame.hotspot[1],
                    )
                    .expect("client cursor");
                    el.create_custom_cursor(src)
                });
                made.collect()
            });
            Self { window, cursors }
        }

        pub fn has_focus(&self) -> bool {
            self.window.has_focus()
        }

        pub fn full(&self) -> bool {
            self.window.fullscreen().is_some()
        }

        pub fn fill_screen(&self, full: bool) {
            let whole = Fullscreen::Borderless(None);
            self.window.set_fullscreen(full.then_some(whole));
        }

        /// Shows a pointer's picture, by its kind and its frame; the system's own for none.
        pub fn point(&self, cursor: Option<(usize, usize)>) {
            match cursor.and_then(|(kind, frame)| self.cursors[kind].get(frame)) {
                Some(cursor) => self.window.set_cursor(cursor.clone()),
                None => self.window.set_cursor(CursorIcon::Default),
            }
        }

        pub fn show_cursor(&self, shown: bool) {
            self.window.set_cursor_visible(shown);
        }

        pub fn to_front(&self) {
            self.window.focus_window();
        }

        pub fn call(&self, call: UserAttentionType) {
            self.window.request_user_attention(Some(call));
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod place {
    use super::*;
    use crate::browser::tell;

    /// The page's canvas. The page does what it is told.
    #[derive(Default)]
    pub struct Pane {
        pub focus: bool,
        pub full: bool,
    }

    impl Pane {
        pub fn has_focus(&self) -> bool {
            self.focus
        }

        pub fn full(&self) -> bool {
            self.full
        }

        pub fn fill_screen(&self, full: bool) {
            tell("full", if full { "on" } else { "" });
        }

        pub fn point(&self, cursor: Option<(usize, usize)>) {
            let name = cursor.map(|(kind, frame)| format!("{kind} {frame}"));
            tell("point", &name.unwrap_or_default());
        }

        pub fn show_cursor(&self, shown: bool) {
            tell("cursor", if shown { "on" } else { "" });
        }

        pub fn call(&self, _: UserAttentionType) {
            tell("call", "");
        }
    }
}

pub use place::Pane;
