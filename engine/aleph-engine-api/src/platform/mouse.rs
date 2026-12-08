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

use std::any::Any;

///
/// This interface represents the API expected of something that gives the engine access to a
/// device's mouse.
///
pub trait IMouse: Any + Send + Sync + 'static {
    ///
    /// Get the current state of the mouse, last updated at the beginning of the frame
    ///
    fn get_state(&self) -> MouseState;

    ///
    /// Set the position of the mouse
    ///
    fn set_pos(&self, x: f32, y: f32);

    ///
    /// Sets the mouse cursor
    ///
    fn set_cursor(&self, cursor: Cursor);

    ///
    /// Makes the cursor visible
    ///
    fn show_cursor(&self);

    ///
    /// Makes the cursor invisible
    ///
    fn hide_cursor(&self);
}

crate::make_interface_identifier!(AMouse, IMouse);

///
/// Represents the set of cursors available
///
#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Debug, Hash)]
pub enum Cursor {
    Arrow,
    IBeam,
    Wait,
    Crosshair,
    WaitArrow,
    SizeAll,
    SizeNS,
    SizeWE,
    SizeNESW,
    SizeNWSE,
    Hand,
    No,
}

///
/// Represents the state of the mouse this frame
///
#[derive(Clone, Debug)]
pub struct MouseState {
    pub pos: (f32, f32),
    pub buttons: u32,
}

impl MouseState {
    ///
    /// Get the position of the mouse
    ///
    pub fn pos(&self) -> (f32, f32) {
        self.pos
    }

    ///
    /// Is the left mouse button down
    ///
    pub fn left(&self) -> bool {
        self.button(1)
    }

    ///
    /// Is the middle mouse button down
    ///
    pub fn middle(&self) -> bool {
        self.button(2)
    }

    ///
    /// Is the right mouse button down
    ///
    pub fn right(&self) -> bool {
        self.button(3)
    }

    ///
    /// Is mouse button x1 (mouse button 4) down
    ///
    pub fn button_4(&self) -> bool {
        self.button(4)
    }

    ///
    /// Is mouse button x2 (mouse button 5) down
    ///
    pub fn button_5(&self) -> bool {
        self.button(5)
    }

    /// Lookup the `button`th state
    pub fn button(&self, button: u32) -> bool {
        if button == 0 {
            false
        } else {
            (self.buttons & 1 << (button - 1)) != 0
        }
    }
}
