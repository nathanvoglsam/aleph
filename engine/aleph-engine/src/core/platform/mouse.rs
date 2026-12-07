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

use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use api::platform::{Cursor, IMouse, MouseState};
use parking_lot::{Mutex, RwLock};

///
/// Internal enum for representing a mouse request
///
pub(crate) enum MouseRequest {
    SetPos(f32, f32),
    SetCursor(Cursor),
    ShowCursor,
    HideCursor,
}

///
/// The struct that provides the context for, and implements, `IKeyboard`
///
pub struct Mouse {
    /// The current state of the keyboard, as recorded at the beginning of a frame
    pub(crate) state: RwLock<MouseState>,

    /// The request queue that will be flushed and handled at the beginning of the frame after a
    /// request is made
    pub(crate) requests: Mutex<Vec<MouseRequest>>,
}

impl Mouse {
    pub(crate) fn new() -> Arc<Self> {
        let out = Self {
            state: RwLock::new(MouseState {
                pos: (0.0, 0.0),
                buttons: 0,
            }),
            requests: Mutex::new(Vec::new()),
        };
        Arc::new(out)
    }

    ///
    /// Internal function for handling requests made in the last frame
    ///
    pub(crate) fn process_mouse_requests(
        &self,
        window: &sdl3::video::Window,
        mouse_utils: &sdl3::mouse::MouseUtil,
        cursors: &HashMap<Cursor, sdl3::mouse::Cursor>,
    ) {
        for request in self.requests.lock().drain(..) {
            match request {
                MouseRequest::SetPos(x, y) => {
                    log::trace!("Attempting to set new mouse position");
                    mouse_utils.warp_mouse_in_window(window, x, y);
                    log::trace!("Moved mouse to : {}, {}", x, y);
                }
                MouseRequest::SetCursor(cursor) => {
                    // Platforms with no cursor support (iOS) will not put any entries in the cursor
                    // table so we just skip setting the cursor there. Platforms that do have
                    // cursor support will always fill the table so this should always produce
                    // correct behaviour everywhere.
                    if let Some(cursor) = cursors.get(&cursor) {
                        cursor.set();
                    }
                }
                MouseRequest::ShowCursor => {
                    mouse_utils.show_cursor(true);
                }
                MouseRequest::HideCursor => {
                    mouse_utils.show_cursor(false);
                }
            }
        }
    }

    ///
    /// Internal function for getting new mouse state from SDL2
    ///
    pub(crate) fn update_state(&self, event_pump: &sdl3::EventPump) {
        let state = sdl3::mouse::MouseState::new(event_pump);

        *self.state.write().deref_mut() = MouseState {
            pos: (state.x() as f32, state.y() as f32),
            buttons: state.to_sdl_state(),
        };
    }
}

impl IMouse for Mouse {
    fn get_state(&self) -> MouseState {
        let lock = self.state.read();
        lock.deref().clone()
    }

    fn set_pos(&self, x: f32, y: f32) {
        self.requests.lock().push(MouseRequest::SetPos(x, y));
    }

    fn set_cursor(&self, cursor: Cursor) {
        self.requests.lock().push(MouseRequest::SetCursor(cursor));
    }

    fn show_cursor(&self) {
        self.requests.lock().push(MouseRequest::ShowCursor);
    }

    fn hide_cursor(&self) {
        self.requests.lock().push(MouseRequest::HideCursor);
    }
}
