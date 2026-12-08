//
//
// This file is a part of Aleph
//
// https://github.com/nathanvoglsam/aleph
//
// MIT License
//
// Copyright (c) 2020 Aleph Engine
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.
//

use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::Arc;

use api::platform::{
    HasDisplayHandle, HasWindowHandle, IWindow, RawDisplayHandle, RawWindowHandle,
};
use raw_window_handle::{DisplayHandle, HandleError, WindowHandle};
use sdl3::video::FullscreenType;

///
/// The struct that provides the context for, and implements, `IWindow`
///
pub struct Window {
    /// Handle to the SDL3 window
    pub(crate) window: RefCell<sdl3::video::Window>,

    /// The window's display handle
    pub(crate) display_handle: RawDisplayHandle,

    /// The window's window handle
    pub(crate) window_handle: RawWindowHandle,

    /// The 'CAMetalLayer' pointer for the window, only available on Metal (Apple) platforms.
    pub(crate) metal_layer: Option<NonNull<c_void>>,
}

impl Window {
    ///
    /// Internal function for initializing the engine window
    ///
    pub(crate) fn new(
        video_ctx: &sdl3::VideoSubsystem,
        title: &str,
    ) -> (Arc<Self>, sdl3::video::Window) {
        let mut window = video_ctx.window(title, 1280, 720);
        window.resizable();
        window.high_pixel_density();

        #[cfg(any(target_os = "macos", target_os = "ios"))]
        {
            window.metal_view();
        }

        #[cfg(any(target_os = "ios"))]
        {
            window.fullscreen();
        }

        let mut window = window.build().expect("Failed to create window");

        let (display_handle, window_handle, metal_layer) = {
            #[cfg(not(any(target_os = "macos", target_os = "ios")))]
            {
                (
                    window.display_handle().unwrap().as_raw(),
                    window.window_handle().unwrap().as_raw(),
                    None,
                )
            }

            #[cfg(any(target_os = "macos", target_os = "ios"))]
            unsafe {
                use raw_window_handle::{AppKitWindowHandle, UiKitWindowHandle};
                use sdl3::sys::metal::{SDL_Metal_CreateView, SDL_Metal_GetLayer};

                let window_handle = window.window_handle().unwrap();
                let (window_handle, metal_layer) = match window_handle.as_raw() {
                    RawWindowHandle::AppKit(_) => {
                        let ns_view = NonNull::new(SDL_Metal_CreateView(window.raw())).unwrap();
                        let metal_layer = NonNull::new(SDL_Metal_GetLayer(ns_view.as_ptr()));
                        let window_handle =
                            RawWindowHandle::AppKit(AppKitWindowHandle::new(ns_view));
                        (window_handle, metal_layer)
                    }
                    RawWindowHandle::UiKit(_) => {
                        let ui_view = NonNull::new(SDL_Metal_CreateView(window.raw())).unwrap();
                        let metal_layer = NonNull::new(SDL_Metal_GetLayer(ui_view.as_ptr()));
                        let window_handle = RawWindowHandle::UiKit(UiKitWindowHandle::new(ui_view));
                        (window_handle, metal_layer)
                    }
                    _ => {
                        panic!("Unexpected window handle for current platform!");
                    }
                };
                let display_handle = window.display_handle().unwrap().as_raw();

                (display_handle, window_handle, metal_layer)
            }
        };

        let out = Self {
            window: RefCell::new(window.clone()),
            display_handle,
            window_handle,
            metal_layer,
        };

        window.raise();

        (Arc::new(out), window)
    }

    ///
    /// Internal function for handling internal reactions to window events then pushing them to the
    /// event queue
    ///
    pub(crate) fn process_window_event(&self, event: sdl3::event::WindowEvent) {
        match &event {
            sdl3::event::WindowEvent::Resized(width, height) => {
                log::trace!("Window logical size changed: {}x{}", width, height);
            }

            sdl3::event::WindowEvent::PixelSizeChanged(width, height) => {
                log::trace!("Window pixel size changed: {}x{}", width, height);
            }
            sdl3::event::WindowEvent::DisplayChanged(v) => {
                log::trace!("Window display changed: {v}");
            }
            sdl3::event::WindowEvent::Moved(_, _)
            | sdl3::event::WindowEvent::FocusGained
            | sdl3::event::WindowEvent::FocusLost
            | sdl3::event::WindowEvent::Minimized
            | sdl3::event::WindowEvent::Maximized
            | sdl3::event::WindowEvent::Restored
            | sdl3::event::WindowEvent::CloseRequested
            | sdl3::event::WindowEvent::MouseEnter
            | sdl3::event::WindowEvent::MouseLeave
            | sdl3::event::WindowEvent::HitTest(_, _)
            | sdl3::event::WindowEvent::Shown
            | sdl3::event::WindowEvent::Hidden
            | sdl3::event::WindowEvent::Exposed
            | sdl3::event::WindowEvent::ICCProfChanged
            | sdl3::event::WindowEvent::Occluded => {}
            sdl3::event::WindowEvent::None => {
                log::trace!("Got window event 'None'");
            }
        }
    }
}

impl IWindow for Window {
    fn title(&self) -> String {
        self.window.borrow().title().to_owned()
    }

    fn set_title(&self, title: &str) {
        log::trace!("Attempting to set window title to '{title}'");
        let _ = self
            .window
            .borrow_mut()
            .set_title(title)
            .inspect_err(|e| log::warn!("Failed to set window title: '{e}'"));
    }

    fn size(&self) -> (u32, u32) {
        self.window.borrow().size()
    }

    fn set_size(&self, width: u32, height: u32) {
        log::trace!("Attempting to set window size to '{width}x{height}'");
        let _ = self
            .window
            .borrow_mut()
            .set_size(width, height)
            .inspect_err(|e| log::warn!("Failed to set window size: '{e}'"));
    }

    fn drawable_size(&self) -> (u32, u32) {
        self.window.borrow().size_in_pixels()
    }

    fn fullscreen(&self) -> bool {
        self.window.borrow().fullscreen_state() != FullscreenType::Off
    }

    fn go_fullscreen(&self) {
        log::trace!("Attempting to go fullscreen");
        let _ = self
            .window
            .borrow_mut()
            .set_fullscreen(true)
            .inspect_err(|e| log::warn!("Failed to set window fullscreen: '{e}'"));
    }

    fn go_windowed(&self) {
        log::trace!("Attempting to go windowed mode");

        let _ = self
            .window
            .borrow_mut()
            .set_fullscreen(false)
            .inspect_err(|e| log::warn!("Failed to set window to windowed: '{e}'"));
    }

    fn toggle_fullscreen(&self) {
        if self.fullscreen() {
            self.go_windowed();
        } else {
            self.go_fullscreen();
        }
    }

    fn current_content_scale(&self) -> f32 {
        self.window
            .borrow()
            .get_display()
            .ok()
            .map(|v| v.get_content_scale().ok())
            .flatten()
            .unwrap_or(1.0)
    }

    fn current_display_scale(&self) -> f32 {
        self.window.borrow().display_scale()
    }

    fn current_pixel_density(&self) -> f32 {
        self.window.borrow().pixel_density()
    }

    fn metal_layer(&self) -> Option<NonNull<c_void>> {
        self.metal_layer
    }

    fn start_text_input(&self) {
        self.window
            .borrow()
            .subsystem()
            .text_input()
            .start(&self.window.borrow());
    }

    fn text_input_active(&self) -> bool {
        self.window
            .borrow()
            .subsystem()
            .text_input()
            .is_active(&self.window.borrow())
    }

    fn stop_text_input(&self) {
        self.window
            .borrow()
            .subsystem()
            .text_input()
            .stop(&self.window.borrow());
    }
}

impl HasDisplayHandle for Window {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        let handle = self.display_handle;
        unsafe { Ok(DisplayHandle::borrow_raw(handle)) }
    }
}

impl HasWindowHandle for Window {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let handle = self.window_handle;
        unsafe { Ok(WindowHandle::borrow_raw(handle)) }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        unsafe {
            use sdl3::sys::metal::SDL_Metal_DestroyView;
            let state = self.state.write();

            match &state.window_handle {
                RawWindowHandle::UiKit(v) => {
                    SDL_Metal_DestroyView(v.ui_view.as_ptr());
                }
                RawWindowHandle::AppKit(v) => {
                    SDL_Metal_DestroyView(v.ns_view.as_ptr());
                }
                _ => {
                    panic!("Unsupported window handle type");
                }
            }
        }
    }
}
