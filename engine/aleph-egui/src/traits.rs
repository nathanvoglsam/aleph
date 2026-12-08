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
use std::cell::RefCell;
use std::ops::DerefMut;
use std::sync::Mutex;

use aleph_alloc::instrumentation::IAllocationCategory;
use egui::{ClippedPrimitive, FullOutput, RawInput};
use engine_api::make_interface_identifier;

use crate::Egui;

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

/// Concrete implementation of `IEguiHost`.
///
/// The [`EguiHost`] drives the egui frame (via [`egui::Context::run_pass`]) and, together with its
/// paired [`EguiHostPinned`], iterates all registered UI callbacks within the pass, removing any
/// that report they are finished.
pub struct EguiHost {
    ctx: egui::Context,
    /// The callbacks currently being run each frame.
    callbacks: Mutex<Vec<Box<dyn FnMut(&egui::Context) -> bool + Send>>>,
    /// Callbacks registered since the last frame, flushed into `callbacks` before the next frame.
    /// Keeping these separate lets a running callback register further callbacks without deadlock.
    pending: Mutex<Vec<Box<dyn FnMut(&egui::Context) -> bool + Send>>>,
}

impl EguiHost {
    /// Creates a new [`EguiHost`] and its paired [`EguiHostPinned`], sharing a single
    /// [`egui::Context`].
    pub fn new_pair() -> (EguiHost, EguiHostPinned) {
        let ctx = egui::Context::default();
        let host = EguiHost {
            ctx: ctx.clone(),
            callbacks: Mutex::new(Vec::new()),
            pending: Mutex::new(Vec::new()),
        };
        let pinned = EguiHostPinned {
            ctx,
            callbacks: RefCell::new(Vec::new()),
            pending: RefCell::new(Vec::new()),
        };
        (host, pinned)
    }

    pub(crate) const fn context(&self) -> &egui::Context {
        &self.ctx
    }

    /// Moves any callbacks registered since the last frame into the active callback list.
    fn flush_pending(&self) {
        let mut pending = self.pending.lock().unwrap();
        if pending.is_empty() {
            return;
        }
        self.callbacks.lock().unwrap().extend(pending.drain(..));
    }
}

/// Runs a full egui frame: begins the pass, invokes every registered UI callback (across both the
/// [`EguiHost`] and its paired [`EguiHostPinned`]), and ends the pass, returning egui's
/// [`FullOutput`].
pub(crate) fn run_frame(
    host: &EguiHost,
    pinned: &EguiHostPinned,
    new_input: RawInput,
) -> FullOutput {
    Egui::with(|| {
        host.flush_pending();
        pinned.flush_pending();
        host.ctx.run_pass(new_input, |ctx| {
            run_callbacks(ctx, &mut host.callbacks.lock().unwrap());
            run_callbacks(ctx, &mut pinned.callbacks.borrow_mut());
        })
    })
}

/// Invokes each callback in `callbacks`, removing any that return `false` (indicating they are
/// finished).
fn run_callbacks<C>(ctx: &egui::Context, callbacks: &mut Vec<Box<C>>)
where
    C: FnMut(&egui::Context) -> bool + ?Sized,
{
    callbacks.retain_mut(|cb| cb(ctx));
}

impl IEguiHost for EguiHost {
    fn get_context(&self) -> egui::Context {
        self.ctx.clone()
    }

    fn add_callback(&self, cb: Box<dyn FnMut(&egui::Context) -> bool + Send>) {
        self.pending.lock().unwrap().push(cb);
    }
}

/// Concrete implementation of `IEguiHostPinned`.
///
/// This holds the main-thread-pinned (`!Send`) UI callbacks. It shares the same [`egui::Context`]
/// as its paired [`EguiHost`].
pub struct EguiHostPinned {
    ctx: egui::Context,
    /// The callbacks currently being run each frame.
    callbacks: RefCell<Vec<Box<dyn FnMut(&egui::Context) -> bool>>>,
    /// Callbacks registered since the last frame, flushed into `callbacks` before the next frame.
    /// Keeping these separate lets a running callback register further callbacks without a borrow
    /// conflict.
    pending: RefCell<Vec<Box<dyn FnMut(&egui::Context) -> bool>>>,
}

impl EguiHostPinned {
    /// Moves any callbacks registered since the last frame into the active callback list.
    fn flush_pending(&self) {
        let mut pending = self.pending.borrow_mut();
        if pending.is_empty() {
            return;
        }
        self.callbacks.borrow_mut().extend(pending.drain(..));
    }
}

impl IEguiHostPinned for EguiHostPinned {
    fn get_context(&self) -> egui::Context {
        self.ctx.clone()
    }

    fn add_callback(&self, cb: Box<dyn FnMut(&egui::Context) -> bool>) {
        self.pending.borrow_mut().push(cb);
    }
}

///
/// This interface is used as a slot for storing/passing the egui rendering data off to a renderer.
///
/// A renderer can choose to support egui by checking for this interface, and using it to get the
/// current frame's paint jobs.
///
pub trait IEguiRenderData: Any + Send + Sync {
    /// Replace the old paint job data with the newly provided data.
    fn put(&self, data: RenderData);

    /// Take the current paint job data, leaving an empty job list in its place.
    fn take(&self) -> RenderData;
}

make_interface_identifier!(AEguiRenderData, IEguiRenderData);

pub struct RenderData {
    pub primitives: Vec<ClippedPrimitive>,
    pub textures_delta: egui::TexturesDelta,
}

/// Concrete implementation of `IEguiRenderData`
pub struct EguiRenderData {
    slot: Mutex<Option<RenderData>>,
}

impl Default for EguiRenderData {
    fn default() -> Self {
        Self {
            slot: Mutex::new(None),
        }
    }
}

impl IEguiRenderData for EguiRenderData {
    fn put(&self, data: RenderData) {
        let mut slot_lock = self.slot.lock().unwrap();
        let slot = slot_lock.deref_mut();
        *slot = Some(data);
    }

    fn take(&self) -> RenderData {
        let mut slot = None;
        std::mem::swap(self.slot.lock().unwrap().deref_mut(), &mut slot);
        slot.unwrap()
    }
}
