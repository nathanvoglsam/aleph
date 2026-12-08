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
/// device's clipboard.
///
pub trait IClipboard: Any + 'static {
    ///
    /// Gets if the clipboard currently contains any text.
    ///
    fn has(&self) -> bool;

    ///
    /// Gets the current clipboard text, if there is some.
    ///
    fn get(&self) -> Option<String>;

    ///
    /// Sets the current clipboard text
    ///
    fn set(&self, value: &str);

    ///
    /// Gets the current primary selection text, if there is some.
    ///
    /// This is only relevant on X11 and Wayland, where the primary selection is a separate
    /// clipboard-like store that can be pasted with the middle mouse button. On platforms without
    /// a primary selection this will simply return `None`.
    ///
    fn get_primary_selection(&self) -> Option<String>;

    ///
    /// Sets the current primary selection text.
    ///
    /// See [`IClipboard::get_primary_selection`] for a description of the primary selection. This
    /// is a no-op on platforms without a primary selection.
    ///
    fn set_primary_selection(&self, value: &str);

    ///
    /// Sets the current clipboard to the provided RGBA8 image.
    ///
    /// `rgba` is tightly packed, with `width * height * 4` bytes. Returns `true` if the image was
    /// successfully placed on the clipboard, or `false` if the platform does not support image
    /// clipboard contents.
    ///
    fn set_image(&self, rgba: &[u8], width: u32, height: u32) -> bool;

    ///
    /// Gets the current clipboard image, if the clipboard contains one.
    ///
    /// Returns `None` if the clipboard does not contain an image, or if the platform does not
    /// support reading image clipboard contents. The returned tuple is `(rgba, width, height)`,
    /// where `rgba` is tightly packed `width * height * 4` bytes.
    ///
    fn get_image(&self) -> Option<(Vec<u8>, u32, u32)>;
}

crate::make_interface_identifier!(AClipboard, IClipboard);
