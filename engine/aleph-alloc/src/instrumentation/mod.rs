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

mod category_registry;
mod instrumented;
mod tagged;

pub use aleph_malloc_info::get_allocated_bytes;
pub use category_registry::*;
pub use instrumented::*;
pub use tagged::*;

/// Utility for getting an [`Allocator`] instance wrapping [`System`] with the given category.
///
/// [`Allocator`]: std::alloc::Allocator
/// [`System`]: std::alloc::System
pub const fn system<T: IAllocationCategory>() -> Instrumented<T> {
    Instrumented::new(crate::root())
}

/// Utility for getting an [`Allocator`] instance wrapping [`System`] with a [`Tagged`] allocator.
///
/// [`Allocator`]: std::alloc::Allocator
/// [`System`]: std::alloc::System
pub const fn system_tagged() -> Tagged {
    Tagged::new(crate::root())
}

/// The default allocation category.
pub struct Uncategorized;
crate::new_alloc_category!(Uncategorized, "01991417-00b8-7662-847e-369720bdb172");

/// This macro is a utility for registering a global [`Tagged`] allocator. It delegates allocating
/// to [`std::alloc::System`].
#[cfg(feature = "instrumentation-enabled")]
#[macro_export]
macro_rules! register_global_allocator {
    () => {
        #[global_allocator]
        static GLOBAL_TAGGED: $crate::instrumentation::Tagged =
            $crate::instrumentation::Tagged::new($crate::root());
    };
}

#[cfg(not(feature = "instrumentation-enabled"))]
#[macro_export]
macro_rules! register_global_allocator {
    () => {
        #[global_allocator]
        static GLOBAL: $crate::Root = $crate::root();
    };
}

/// Returns whether the 'instrumentation-enabled' feature is enabled.
pub const fn is_instrumentation_enabled() -> bool {
    cfg!(feature = "instrumentation-enabled")
}

/// Allocation instrumentation function. This will tag the given allocation into our internal
/// allocation tracking (category) as well as any enabled profiling tools.
///
/// Only use this if you have no alternative.
///
/// # Safety
///
/// - 'ptr' must be allocated and valid for 'size' bytes.
/// - 'c.name' must be a _static_ string.
/// - 'emit_alloc' can only be called once per individual allocation
#[inline(always)]
#[allow(unused)]
pub unsafe fn emit_alloc(c: &'static CategoryInfo, ptr: *mut u8, size: usize) {
    #[cfg(feature = "instrumentation-enabled")]
    unsafe {
        use std::sync::atomic::Ordering;

        if size == 0 {
            return;
        }

        if c.id() == &Uncategorized::ID {
            aleph_profile::emit_alloc(ptr, size);
        } else {
            aleph_profile::emit_alloc_n(ptr, size, c.name().to_cstr());
        }

        c.bytes_allocated.fetch_add(size, Ordering::Relaxed);
    }
}

/// Allocation instrumentation function. This will tag the given allocation into our internal
/// allocation tracking (category) as well as any enabled profiling tools.
///
/// Only use this if you have no alternative.
///
/// # Safety
///
/// - 'ptr' must still be live.
/// - 'ptr' must have been allocated with a matching 'emit_alloc' call using the exact same 'c'
/// - 'emit_free' can only be called once per individual allocation
#[inline(always)]
#[allow(unused)]
pub unsafe fn emit_free(c: &'static CategoryInfo, ptr: *mut u8, size: usize) {
    #[cfg(feature = "instrumentation-enabled")]
    unsafe {
        use std::sync::atomic::Ordering;

        if size == 0 {
            return;
        }

        c.bytes_allocated.fetch_sub(size, Ordering::Relaxed);

        if c.id() == &Uncategorized::ID {
            aleph_profile::emit_free(ptr);
        } else {
            aleph_profile::emit_free_n(ptr, c.name().to_cstr());
        }
    }
}
