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

use aleph_engine_api::make_interface_identifier;

///
/// This interface drives the egui frame and hosts the set of UI callbacks that run within it.
///
/// This is the `Send + Sync` variant. It accepts `Send` UI callbacks, so multi-threaded code can
/// register UI with it. The callbacks themselves still execute on the thread that drives the frame.
///
pub trait IEguiHost: Any + Send + Sync {
    /// Gets a handle to the egui [`egui::Context`].
    fn get_context(&self) -> egui::Context;

    /// Registers a UI callback.
    ///
    /// The callback is queued and will begin running on a subsequent frame.
    fn add_callback(&self, cb: Box<dyn FnMut(&egui::Context) -> bool + Send>);
}

make_interface_identifier!(AEguiHost, IEguiHost);

///
/// This interface drives the egui frame and hosts the set of UI callbacks that run within it.
///
/// This is the main-thread-pinned (`!Send`) variant. It accepts `!Send` UI callbacks, which is
/// useful for state that is not safe to move across threads. The callbacks themselves still execute
/// on the thread that drives the frame.
///
pub trait IEguiHostPinned: Any {
    /// Gets a handle to the egui [`egui::Context`].
    fn get_context(&self) -> egui::Context;

    /// Registers a UI callback.
    ///
    /// The callback is queued and will begin running on a subsequent frame.
    fn add_callback(&self, cb: Box<dyn FnMut(&egui::Context) -> bool>);
}

make_interface_identifier!(AEguiHostPinned, IEguiHostPinned);
