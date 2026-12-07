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

/// Exposes a stream of events from the platform integration. This is the base level where
/// window, keyboard, and other events are exposed.
///
/// Logically the events are collected into a stream. The stream is indexed monotonically. Clients
/// of the stream use [`IEventsRing::read_events`] to read events from the stream, by asking for
/// a range of events starting at a given index. The 'head' of the stream is monotonic, and grows
/// as events are polled from the system.
///
/// Physically, the events are collected into a ring buffer of a limited size. The platform will
/// collect and store events into the ring, overwriting older events as new events are added. If the
/// caller asks for events that were too old and have been overwritten they will instead receive an
/// 'Unknown' event.
///
/// What this means is that if clients do not consume events fast enough, they will miss events.
/// This is an acceptable trade-off since we expect clients to consume events fast enough.
///
/// # Details
///
/// The typical use case for this API are systems that must consume raw, platform level input from
/// the system. Think input mappers or UI input handlers. Each distinct reader is expected to
/// maintain their own monotonic counter to index into the ring buffer. Each unique counter can be
/// considered a separate stream of events, so long as they do not miss events. This strongly
/// decouples the event stream itself from the clients that consume it.
///
/// # Ordering
///
/// Events are inserted into the ring buffer in the order they are polled from the system. No
/// guarantee is made about the order w.r.t. timestamp order.
pub trait IEventsRing: std::any::Any {
    /// Read events from the event buffer, starting at the given index. Will read up to `dst.len()`
    /// events. May read less if there aren't enough events available.
    ///
    /// The caller may ask for events that have been pushed off the end of the ring buffer. This is
    /// valid, and the implementation will yield 'Unknown' for each event in the requested range
    /// that is outside the current range of the ring buffer.
    ///
    /// No events will be returned if the requested range extends beyond the head of the stream. The
    /// function will return the actual number of events read.
    ///
    /// # Example
    ///
    /// Given a ring buffer of size 4, and a stream counter of 8. The 'stream' logically contains
    /// `[?, ?, ?, ?, A, B, C, D]`.
    ///
    /// If the caller asks for 4 events, starting at index 4, they will receive `[A, B, C, D]`.
    ///
    /// If the caller asks for 4 events, starting at index 2, they will receive `[?, ?, A, B]`.
    ///
    /// If the caller asks for 4 events, starting at index 10, they will receive `[]`.
    fn read_events(&self, index: u64, dst: &mut [sdl3::event::Event]) -> usize;
}

crate::make_interface_identifier!(AEventsRing, IEventsRing);

/// A cursor into an event ring, used to track the position of an independent reader.
///
/// This cursor allows an independent reader to keep track of its position in the event stream,
/// ensuring that it can resume reading from where it left off without interfering with other
/// readers.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct EventsRingCursor {
    cursor: u64,
}

impl EventsRingCursor {
    /// Creates a new cursor starting at the beginning of the event stream.
    pub const fn new() -> Self {
        Self { cursor: 0 }
    }

    /// Iterates over all events currently available after this cursor's position.
    ///
    /// Only events yielded by the iterator advance the cursor. Dropping the iterator before it is
    /// exhausted therefore allows a later iterator to resume at the same position.
    pub fn iter<'ring, T: IEventsRing + ?Sized, const BLOCK_SIZE: usize>(
        &mut self,
        ring: &'ring T,
    ) -> EventsRingCursorIterator<'_, 'ring, T, BLOCK_SIZE> {
        EventsRingCursorIterator::new(self, ring)
    }
}

/// An iterator over events in an event ring, starting from a specific cursor position.
///
/// This iterator yields events in order, advancing the cursor only for events that are actually
/// returned. It stops when it reaches the head of the event stream.
pub struct EventsRingCursorIterator<'a, 'b, T: IEventsRing + ?Sized, const BLOCK_SIZE: usize> {
    cursor: &'a mut EventsRingCursor,
    ring: &'b T,
    block: [sdl3::event::Event; BLOCK_SIZE],
    next: usize,
    end: usize,
}

impl<'a, 'b, T: IEventsRing + ?Sized, const BLOCK_SIZE: usize>
    EventsRingCursorIterator<'a, 'b, T, BLOCK_SIZE>
{
    pub fn new(cursor: &'a mut EventsRingCursor, ring: &'b T) -> Self {
        assert!(
            BLOCK_SIZE > 0,
            "event ring iterator block size must be greater than zero"
        );
        Self {
            cursor,
            ring,
            block: std::array::from_fn(|_| sdl3::event::Event::Unknown {
                timestamp: 0,
                type_: 0,
            }),
            next: 0,
            end: 0,
        }
    }
}

impl<'a, 'b, T: IEventsRing + ?Sized, const BLOCK_SIZE: usize> Iterator
    for EventsRingCursorIterator<'a, 'b, T, BLOCK_SIZE>
{
    type Item = sdl3::event::Event;

    fn next(&mut self) -> Option<Self::Item> {
        if self.next == self.end {
            self.end = self.ring.read_events(self.cursor.cursor, &mut self.block);
            self.next = 0;
            if self.end == 0 {
                return None;
            }
        }

        let new_cursor = self
            .cursor
            .cursor
            .checked_add(1)
            .expect("Event ring cursor exhausted. How?");

        // Use replace to take the event out of the block, leaving an 'Unknown' event in its place.
        // Some (very rare) events contain allocated resources, so we move the event instead of
        // cloning it.
        let event = std::mem::replace(
            &mut self.block[self.next],
            sdl3::event::Event::Unknown {
                timestamp: 0,
                type_: 0,
            },
        );
        self.next += 1;
        self.cursor.cursor = new_cursor;
        Some(event)
    }
}
