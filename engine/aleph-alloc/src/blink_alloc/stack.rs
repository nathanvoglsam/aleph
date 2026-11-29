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

use std::alloc::{AllocError, Allocator, Layout};
use std::cell::{Cell, UnsafeCell};
use std::marker::PhantomPinned;
use std::pin::Pin;
use std::ptr::{self, NonNull};

use crate::blink_alloc::api::BlinkAllocator;

#[inline(always)]
fn is_aligned_to(value: usize, align: usize) -> bool {
    debug_assert!(align.is_power_of_two());
    let mask = align - 1;
    value & mask == 0
}

#[inline(always)]
fn align_up(value: usize, align: usize) -> Option<usize> {
    debug_assert!(align.is_power_of_two());
    let mask = align - 1;
    Some(value.checked_add(mask)? & !mask)
}

/// The inline block of memory owned by the allocator.
///
/// The alignment of the block itself only reduces padding for common layouts;
/// allocations are aligned by their absolute address.
#[repr(align(16))]
struct Block<const N: usize>([u8; N]);

/// Single-threaded blink allocator backed by a fixed inline block of memory.
///
/// Unlike [`BlinkAlloc`](crate::blink_alloc::BlinkAlloc), this allocator does
/// not acquire chunks from an inner allocator. Instead it owns a single
/// `[u8; N]` block inline (typically on the stack of its owner) and
/// sub-allocates out of it.
///
/// The block size is fixed at compile time by the const generic `N`. Once the
/// block is exhausted, further allocations return [`AllocError`]; it never
/// grows.
///
/// Deallocation is a no-op. All memory is reclaimed by [`reset`](StackBlinkAlloc::reset).
///
/// This allocator is single-threaded: interior mutability is provided through
/// [`Cell`] and [`UnsafeCell`], so it is `!Sync` but may be sent to another
/// thread.
///
/// # Example
///
/// ```
/// # use std::alloc::Allocator;
/// # use aleph_alloc::blink_alloc::StackBlinkAlloc;
/// let mut storage = std::pin::pin!(StackBlinkAlloc::<1024>::new());
/// let allocator = storage.as_ref().allocator();
/// let layout = std::alloc::Layout::new::<[u32; 8]>();
/// let ptr = allocator.allocate(layout).unwrap();
/// unsafe { std::ptr::write(ptr.cast::<[u32; 8]>().as_ptr(), [1, 2, 3, 4, 5, 6, 7, 8]); }
/// drop(allocator);
/// storage.as_mut().reset();
/// ```
pub struct StackBlinkAlloc<const N: usize> {
    block: UnsafeCell<Block<N>>,
    /// Pointer to the next free byte, or null until the allocator is pinned.
    cursor: Cell<*mut u8>,
    _pin: PhantomPinned,
}

// The cursor is only initialized while the allocator is pinned, so it remains
// valid when the pinned allocator is moved between threads.
unsafe impl<const N: usize> Send for StackBlinkAlloc<N> {}

/// A handle to a pinned [`StackBlinkAlloc`].
///
/// Allocations made through this handle remain valid until the underlying allocator is reset or
/// dropped. The allocator itself cannot be moved while this handle exists.
#[derive(Clone, Copy)]
pub struct StackBlinkAllocRef<'a, const N: usize> {
    alloc: Pin<&'a StackBlinkAlloc<N>>,
}

impl<const N: usize> Default for StackBlinkAlloc<N> {
    #[inline(always)]
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> StackBlinkAlloc<N> {
    /// Creates a new stack-backed blink allocator.
    #[inline(always)]
    pub const fn new() -> Self {
        StackBlinkAlloc {
            block: UnsafeCell::new(Block([0; N])),
            cursor: Cell::new(ptr::null_mut()),
            _pin: PhantomPinned,
        }
    }

    /// Returns the size of the internal block in bytes.
    #[inline(always)]
    pub const fn capacity(&self) -> usize {
        N
    }

    /// Returns the number of bytes currently allocated from the internal block.
    #[inline(always)]
    pub fn used(&self) -> usize {
        let cursor = self.cursor.get();
        if cursor.is_null() {
            return 0;
        }

        cursor as usize - self.base() as usize
    }

    /// Returns an allocator handle tied to this allocator's pinned location.
    #[inline(always)]
    pub fn allocator(self: Pin<&Self>) -> StackBlinkAllocRef<'_, N> {
        let alloc = self.get_ref();
        if alloc.cursor.get().is_null() {
            alloc.cursor.set(alloc.base());
        }
        StackBlinkAllocRef { alloc: self }
    }

    /// Resets the allocator, reclaiming all memory.
    ///
    /// The allocator must not be reset while allocations made through an allocator handle are
    /// still in use.
    #[inline(always)]
    pub fn reset(self: Pin<&mut Self>) {
        let alloc = self.as_ref().get_ref();
        alloc.cursor.set(alloc.base());
    }

    /// Returns the base address of the internal block.
    #[inline(always)]
    fn base(&self) -> *mut u8 {
        self.block.get().cast::<u8>()
    }

    /// Returns the one-past-the-end address of the internal block.
    #[inline(always)]
    fn end(&self) -> *mut u8 {
        // Safety: the block owns `N` bytes, so this is its one-past-the-end pointer.
        unsafe { self.base().add(N) }
    }
}

unsafe impl<const N: usize> Allocator for StackBlinkAllocRef<'_, N> {
    #[inline(always)]
    fn allocate(&self, layout: Layout) -> Result<NonNull<[u8]>, AllocError> {
        let alloc = self.alloc.get_ref();
        let align = layout.align();
        let size = layout.size();

        let cursor = alloc.cursor.get();
        debug_assert!(!cursor.is_null());
        let cursor_addr = cursor as usize;
        let aligned_addr = align_up(cursor_addr, align).ok_or(AllocError)?;
        let padding = aligned_addr - cursor_addr;

        // Safety: the cursor always points within the block or one-past-the-end.
        let remaining = unsafe { alloc.end().offset_from(cursor) } as usize;
        if padding > remaining || size > remaining - padding {
            return Err(AllocError);
        }

        // Safety: the checked padding and size fit before the end pointer.
        let ptr = unsafe { cursor.add(padding) };
        let next = unsafe { ptr.add(size) };
        alloc.cursor.set(next);

        debug_assert!(is_aligned_to(ptr as usize, align));

        // Safety: `ptr` is non-null and `size` bytes are valid for writes.
        let slice = ptr::slice_from_raw_parts_mut(ptr, size);
        Ok(unsafe { NonNull::new_unchecked(slice) })
    }

    #[inline(always)]
    unsafe fn deallocate(&self, _ptr: NonNull<u8>, _layout: Layout) {}

    #[inline(always)]
    unsafe fn grow(
        &self,
        ptr: NonNull<u8>,
        old_layout: Layout,
        new_layout: Layout,
    ) -> Result<NonNull<[u8]>, AllocError> {
        let alloc = self.alloc.get_ref();
        let addr = ptr.as_ptr() as usize;
        let cursor = alloc.cursor.get();
        debug_assert!(!cursor.is_null());

        if is_aligned_to(addr, new_layout.align()) {
            // Safety: `ptr` was allocated with `old_layout`.
            let old_end = unsafe { ptr.as_ptr().add(old_layout.size()) };
            if old_end == cursor {
                let growth = new_layout.size() - old_layout.size();
                // Safety: both pointers belong to the inline block.
                let remaining = unsafe { alloc.end().offset_from(cursor) } as usize;
                if growth <= remaining {
                    // Safety: the growth fits before the end pointer.
                    alloc.cursor.set(unsafe { cursor.add(growth) });
                    let slice = ptr::slice_from_raw_parts_mut(ptr.as_ptr(), new_layout.size());
                    return Ok(unsafe { NonNull::new_unchecked(slice) });
                }
            }
        }

        let new_ptr = self.allocate(new_layout)?;
        // Safety: both allocations are valid for at least `old_layout.size()` bytes
        // and do not overlap.
        unsafe {
            ptr::copy_nonoverlapping(
                ptr.as_ptr(),
                new_ptr.as_ptr().cast::<u8>(),
                old_layout.size(),
            );
        }
        Ok(new_ptr)
    }

    #[inline(always)]
    unsafe fn shrink(
        &self,
        ptr: NonNull<u8>,
        _old_layout: Layout,
        new_layout: Layout,
    ) -> Result<NonNull<[u8]>, AllocError> {
        if is_aligned_to(ptr.as_ptr() as usize, new_layout.align()) {
            let slice = ptr::slice_from_raw_parts_mut(ptr.as_ptr(), new_layout.size());
            return Ok(unsafe { NonNull::new_unchecked(slice) });
        }

        let new_ptr = self.allocate(new_layout)?;
        // Safety: both allocations are valid for at least `new_layout.size()` bytes
        // and do not overlap.
        unsafe {
            ptr::copy_nonoverlapping(
                ptr.as_ptr(),
                new_ptr.as_ptr().cast::<u8>(),
                new_layout.size(),
            );
        }
        Ok(new_ptr)
    }
}

unsafe impl<const N: usize> BlinkAllocator for StackBlinkAllocRef<'_, N> {
    #[inline(always)]
    fn reset(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blink_alloc::blink::Blink;

    #[test]
    fn test_alloc_reset_reuse() {
        let mut storage = std::pin::pin!(StackBlinkAlloc::<1024>::new());
        let alloc = storage.as_ref().allocator();

        let ptr = alloc.allocate(Layout::new::<usize>()).unwrap();
        unsafe { ptr.cast::<usize>().as_ptr().write(42) };

        storage.as_mut().reset();
        assert_eq!(storage.used(), 0);

        let alloc = storage.as_ref().allocator();
        let ptr = alloc.allocate(Layout::new::<usize>()).unwrap();
        unsafe { ptr.cast::<usize>().as_ptr().write(7) };
        assert_eq!(unsafe { ptr.cast::<usize>().as_ptr().read() }, 7);
    }

    #[test]
    fn test_allocator_is_send() {
        fn assert_send<T: Send>() {}
        assert_send::<StackBlinkAlloc<1024>>();
    }

    #[test]
    fn test_vec() {
        let mut storage = std::pin::pin!(StackBlinkAlloc::<1024>::new());
        let alloc = storage.as_ref().allocator();
        let mut vec = Vec::new_in(alloc);
        vec.extend([1, 2, 3, 4, 5, 6]);
        assert_eq!(vec, [1, 2, 3, 4, 5, 6]);
        drop(vec);
        storage.as_mut().reset();
    }

    #[test]
    fn test_blink_adapter() {
        let mut storage = std::pin::pin!(StackBlinkAlloc::<1024>::new());
        let mut blink = Blink::new_in(storage.as_ref().allocator());
        let a = blink.put(42u32);
        assert_eq!(*a, 42);
        let b = blink.emplace().value("hello".to_owned());
        assert_eq!(*b, "hello");
        blink.reset();
        drop(blink);
        storage.as_mut().reset();
    }

    #[test]
    fn test_overflow() {
        let storage = std::pin::pin!(StackBlinkAlloc::<64>::new());
        let alloc = storage.as_ref().allocator();
        assert!(alloc.allocate(Layout::new::<[u8; 32]>()).is_ok());
        assert!(alloc.allocate(Layout::new::<[u8; 32]>()).is_ok());
        assert!(alloc.allocate(Layout::new::<[u8; 1]>()).is_err());
    }

    #[test]
    fn test_over_aligned() {
        #[repr(align(64))]
        struct OverAligned([u8; 64]);

        let storage = std::pin::pin!(StackBlinkAlloc::<256>::new());
        let alloc = storage.as_ref().allocator();
        let layout = Layout::new::<OverAligned>();
        assert_eq!(layout.align(), 64);

        let ptr = alloc.allocate(layout).unwrap();
        assert_eq!(ptr.cast::<u8>().as_ptr() as usize % 64, 0);
        unsafe {
            let value = OverAligned([7; 64]);
            ptr.cast::<OverAligned>().as_ptr().write(value);
            assert_eq!(ptr.cast::<OverAligned>().as_ptr().read().0[0], 7);
        }
    }

    #[test]
    fn test_alignment_above_page_size() {
        let storage = std::pin::pin!(StackBlinkAlloc::<16384>::new());
        let alloc = storage.as_ref().allocator();
        let layout = Layout::from_size_align(1, 8192).unwrap();
        let ptr = alloc.allocate(layout).unwrap();
        assert_eq!(ptr.cast::<u8>().as_ptr() as usize % 8192, 0);
    }

    #[test]
    fn test_zero_sized_allocations() {
        let storage = std::pin::pin!(StackBlinkAlloc::<0>::new());
        let alloc = storage.as_ref().allocator();
        let layout = Layout::from_size_align(0, 16).unwrap();

        let first = alloc.allocate(layout).unwrap();
        let second = alloc.allocate(layout).unwrap();

        assert_eq!(first.len(), 0);
        assert_eq!(second.len(), 0);
        assert_eq!(first.cast::<u8>(), second.cast::<u8>());
        assert_eq!(storage.used(), 0);
    }

    #[test]
    fn test_alignment_padding_exhaustion_is_atomic() {
        let storage = std::pin::pin!(StackBlinkAlloc::<64>::new());
        let alloc = storage.as_ref().allocator();
        let prefix_layout = Layout::new::<u8>();
        let prefix = alloc.allocate(prefix_layout).unwrap();
        unsafe { prefix.cast::<u8>().as_ptr().write(42) };
        let used_before = storage.used();

        let aligned_layout = Layout::from_size_align(64 - used_before, 16).unwrap();
        assert!(alloc.allocate(aligned_layout).is_err());
        assert_eq!(storage.used(), used_before);
        assert_eq!(unsafe { prefix.cast::<u8>().as_ptr().read() }, 42);
    }

    #[test]
    fn test_grow_in_place_preserves_data() {
        let storage = std::pin::pin!(StackBlinkAlloc::<32>::new());
        let alloc = storage.as_ref().allocator();
        let old_layout = Layout::from_size_align(4, 1).unwrap();
        let old_ptr = alloc.allocate(old_layout).unwrap();
        unsafe { ptr::copy_nonoverlapping([1, 2, 3, 4].as_ptr(), old_ptr.as_ptr() as *mut u8, 4) };

        let new_layout = Layout::from_size_align(8, 1).unwrap();
        let new_ptr = unsafe { alloc.grow(old_ptr.cast(), old_layout, new_layout) }.unwrap();

        assert_eq!(new_ptr.len(), 8);
        assert_eq!(new_ptr.cast::<u8>(), old_ptr.cast::<u8>());
        assert_eq!(
            unsafe { std::slice::from_raw_parts(new_ptr.as_ptr() as *const u8, 4) },
            [1, 2, 3, 4]
        );
        assert_eq!(storage.used(), 8);
    }

    #[test]
    fn test_grow_moves_and_preserves_data() {
        let storage = std::pin::pin!(StackBlinkAlloc::<32>::new());
        let alloc = storage.as_ref().allocator();
        let old_layout = Layout::from_size_align(4, 1).unwrap();
        let old_ptr = alloc.allocate(old_layout).unwrap();
        unsafe { ptr::copy_nonoverlapping([1, 2, 3, 4].as_ptr(), old_ptr.as_ptr() as *mut u8, 4) };

        let blocker = alloc
            .allocate(Layout::from_size_align(2, 1).unwrap())
            .unwrap();
        unsafe { blocker.cast::<u8>().as_ptr().write(9) };

        let new_layout = Layout::from_size_align(8, 1).unwrap();
        let new_ptr = unsafe { alloc.grow(old_ptr.cast(), old_layout, new_layout) }.unwrap();

        assert_ne!(new_ptr.cast::<u8>(), old_ptr.cast::<u8>());
        assert_eq!(
            unsafe { std::slice::from_raw_parts(new_ptr.as_ptr() as *const u8, 4) },
            [1, 2, 3, 4]
        );
        assert_eq!(storage.used(), 14);
    }

    #[test]
    fn test_grow_failure_is_atomic() {
        let storage = std::pin::pin!(StackBlinkAlloc::<16>::new());
        let alloc = storage.as_ref().allocator();
        let old_layout = Layout::from_size_align(8, 1).unwrap();
        let old_ptr = alloc.allocate(old_layout).unwrap();
        unsafe { ptr::copy_nonoverlapping([1; 8].as_ptr(), old_ptr.as_ptr() as *mut u8, 8) };

        let used_before = storage.used();
        let new_layout = Layout::from_size_align(17, 1).unwrap();
        assert!(unsafe { alloc.grow(old_ptr.cast(), old_layout, new_layout) }.is_err());
        assert_eq!(storage.used(), used_before);
        assert_eq!(
            unsafe { std::slice::from_raw_parts(old_ptr.as_ptr() as *const u8, 8) },
            [1; 8]
        );
    }

    #[test]
    fn test_shrink_stays_in_place_and_reports_new_size() {
        let storage = std::pin::pin!(StackBlinkAlloc::<16>::new());
        let alloc = storage.as_ref().allocator();
        let old_layout = Layout::from_size_align(8, 1).unwrap();
        let old_ptr = alloc.allocate(old_layout).unwrap();
        unsafe {
            ptr::copy_nonoverlapping(
                [1, 2, 3, 4, 5, 6, 7, 8].as_ptr(),
                old_ptr.as_ptr() as *mut u8,
                8,
            )
        };

        let new_layout = Layout::from_size_align(3, 1).unwrap();
        let new_ptr = unsafe { alloc.shrink(old_ptr.cast(), old_layout, new_layout) }.unwrap();

        assert_eq!(new_ptr.cast::<u8>(), old_ptr.cast::<u8>());
        assert_eq!(new_ptr.len(), 3);
        assert_eq!(
            unsafe { std::slice::from_raw_parts(new_ptr.as_ptr() as *const u8, 3) },
            [1, 2, 3]
        );
    }

    #[test]
    fn test_reset_recomputes_alignment_padding() {
        let mut storage = std::pin::pin!(StackBlinkAlloc::<512>::new());
        let alloc = storage.as_ref().allocator();
        alloc.allocate(Layout::new::<u8>()).unwrap();
        let layout = Layout::from_size_align(1, 64).unwrap();
        let first = alloc.allocate(layout).unwrap();
        assert_eq!(first.cast::<u8>().as_ptr() as usize % 64, 0);

        storage.as_mut().reset();
        let alloc = storage.as_ref().allocator();
        alloc.allocate(Layout::new::<u8>()).unwrap();
        let second = alloc.allocate(layout).unwrap();

        assert_eq!(second.cast::<u8>(), first.cast::<u8>());
        assert_eq!(second.cast::<u8>().as_ptr() as usize % 64, 0);
    }

    #[test]
    fn test_repeated_over_aligned_allocations_across_resets() {
        let mut storage = std::pin::pin!(StackBlinkAlloc::<16384>::new());

        for align in [1, 16, 64, 4096, 8192] {
            let layout = Layout::from_size_align(1, align).unwrap();
            for _ in 0..3 {
                let alloc = storage.as_ref().allocator();
                let ptr = alloc.allocate(layout).unwrap();
                assert_eq!(ptr.cast::<u8>().as_ptr() as usize % align, 0);
                storage.as_mut().reset();
            }
        }
    }
}
