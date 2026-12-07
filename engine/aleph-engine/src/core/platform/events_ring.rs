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

use api::platform::IEventsRing;

pub struct EventsRing {
    buffer: Box<[sdl3::event::Event]>,
    head: u64,
}

impl EventsRing {
    /// Constructs a new 'EventsRing' with at least the given capacity. If 'capacity' is not a power
    /// of two, the capacity will be rounded up to the next power of two.
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.next_power_of_two();

        let mut buffer = Vec::with_capacity(capacity);
        buffer.resize(
            capacity,
            sdl3::event::Event::Unknown {
                timestamp: 0,
                type_: 0,
            },
        );
        Self {
            buffer: buffer.into_boxed_slice(),
            head: 0,
        }
    }

    /// Returns the capacity of the ring buffer.
    ///
    /// This is the size of the internal allocation, and represents the upper bound on the number of
    /// meaningful events that can be read from the ring buffer at any one time.
    #[allow(unused)]
    pub const fn capacity(&self) -> usize {
        self.buffer.len()
    }

    /// The number of events that have been pushed into the ring buffer in total.
    ///
    /// # Note
    ///
    /// This is _not_ the number of events stored in the ring buffer. This is the total number of
    /// events that have been pushed into the ring buffer since it was created. The ring can only
    /// hold up to the configured capacity of events. Asking for events beyond the _tail_ of the
    /// ring buffer will return `sdl3::event::Event::Unknown`.
    #[allow(unused)]
    pub const fn stream_size(&self) -> u64 {
        self.head
    }

    /// Push an event onto the head of the ring buffer.
    ///
    /// This will overwrite the oldest event in the ring buffer if it is full.
    pub fn push_back(&mut self, event: sdl3::event::Event) {
        // We guarantee that the buffer size is a power of two. That means we can use the bit mask
        // optimisation to calculate the index of the event to overwrite.
        //
        // Converting i to usize with 'as' is okay since the index wrapping guarantees 'i' fits in a
        // usize.
        debug_assert!(self.buffer.len().is_power_of_two());
        let i = self.head & (self.buffer.len() - 1) as u64;
        self.buffer[i as usize] = event;
        self.head = self
            .head
            .checked_add(1)
            .expect("Event ring exhausted. How?");
    }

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
    pub fn read(&self, index: u64, dst: &mut [sdl3::event::Event]) -> usize {
        if index >= self.head {
            return 0;
        }

        let tail = self.head.saturating_sub(self.buffer.len() as u64);
        let num_read = (self.head - index).min(dst.len() as u64) as usize;
        let num_unknown = tail.saturating_sub(index).min(num_read as u64) as usize;
        dst[..num_unknown].fill(sdl3::event::Event::Unknown {
            timestamp: 0,
            type_: 0,
        });

        let num_resident = num_read - num_unknown;
        if num_resident == 0 {
            return num_read;
        }

        let resident_start = index + num_unknown as u64;
        let buffer_start = (resident_start & (self.buffer.len() - 1) as u64) as usize;
        let num_first = num_resident.min(self.buffer.len() - buffer_start);
        dst[num_unknown..num_unknown + num_first]
            .clone_from_slice(&self.buffer[buffer_start..buffer_start + num_first]);

        let num_second = num_resident - num_first;
        dst[num_unknown + num_first..num_read].clone_from_slice(&self.buffer[..num_second]);

        num_read
    }
}

impl IEventsRing for EventsRing {
    fn read_events(&self, index: u64, dst: &mut [sdl3::event::Event]) -> usize {
        self.read(index, dst)
    }
}

/// Thread-local, sharable wrapper over [`EventsRing`].
pub struct SharedEventsRing {
    inner: RefCell<EventsRing>,
}

impl SharedEventsRing {
    /// See [`EventsRing::new`].
    pub fn new(capacity: usize) -> Self {
        Self {
            inner: RefCell::new(EventsRing::new(capacity)),
        }
    }

    /// See [`EventsRing::capacity`].
    #[allow(unused)]
    pub fn capacity(&self) -> usize {
        self.inner.borrow().capacity()
    }

    /// See [`EventsRing::stream_size`].
    #[allow(unused)]
    pub fn stream_size(&self) -> u64 {
        self.inner.borrow().stream_size()
    }

    /// See [`EventsRing::push_back`].
    pub fn push_back(&self, event: sdl3::event::Event) {
        self.inner.borrow_mut().push_back(event);
    }

    /// See [`EventsRing::read`].
    pub fn read(&self, index: u64, dst: &mut [sdl3::event::Event]) -> usize {
        self.inner.borrow().read(index, dst)
    }
}

impl IEventsRing for SharedEventsRing {
    fn read_events(&self, index: u64, dst: &mut [sdl3::event::Event]) -> usize {
        self.read(index, dst)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use api::platform::{EventsRingCursor, EventsRingCursorIterator, IEventsRing};
    use sdl3::event::Event;

    use super::EventsRing;

    /// A distinguishable event value for use in tests, using the event's `timestamp` field to
    /// uniquely identify it.
    fn quit(timestamp: u64) -> Event {
        Event::Quit { timestamp }
    }

    fn unknown() -> Event {
        Event::Unknown {
            timestamp: 0,
            type_: 0,
        }
    }

    fn is_unknown(event: &Event) -> bool {
        matches!(event, Event::Unknown { .. })
    }

    fn unknowns<const N: usize>() -> [Event; N] {
        std::array::from_fn(|_| unknown())
    }

    struct RecordingRing {
        inner: EventsRing,
        reads: RefCell<Vec<(u64, usize)>>,
    }

    impl IEventsRing for RecordingRing {
        fn read_events(&self, index: u64, dst: &mut [Event]) -> usize {
            self.reads.borrow_mut().push((index, dst.len()));
            self.inner.read(index, dst)
        }
    }

    #[test]
    fn new_reports_zero_stream_size() {
        let ring = EventsRing::new(4);
        assert_eq!(ring.stream_size(), 0);
    }

    #[test]
    fn stream_size_counts_every_pushed_event() {
        let mut ring = EventsRing::new(4);
        for i in 0..10 {
            ring.push_back(quit(i));
        }
        // `stream_size` is the total number of pushes, not the ring capacity.
        assert_eq!(ring.stream_size(), 10);
    }

    #[test]
    fn read_returns_events_in_push_order() {
        let mut ring = EventsRing::new(4);
        for i in 0..4 {
            ring.push_back(quit(i));
        }

        let mut dst: [Event; 4] = unknowns();
        let n = ring.read(0, &mut dst);

        assert_eq!(n, 4);
        assert_eq!(dst, [quit(0), quit(1), quit(2), quit(3)]);
    }

    #[test]
    fn read_within_capacity_is_contiguous() {
        // Capacity larger than the number of pushes: no wrapping has occurred, and no event has
        // been overwritten, so reading from index 0 yields every event.
        let mut ring = EventsRing::new(8);
        for i in 0..3 {
            ring.push_back(quit(i));
        }

        let mut dst: [Event; 4] = unknowns();
        let n = ring.read(0, &mut dst);

        assert_eq!(n, 3);
        assert_eq!(dst[0], quit(0));
        assert_eq!(dst[1], quit(1));
        assert_eq!(dst[2], quit(2));
    }

    #[test]
    fn overwrite_drops_oldest_events_when_full() {
        let mut ring = EventsRing::new(4);
        for i in 0..8 {
            ring.push_back(quit(i));
        }

        // head = 8, tail = 4: only events 4..8 are still resident.
        let mut dst: [Event; 4] = unknowns();
        let n = ring.read(4, &mut dst);

        assert_eq!(n, 4);
        assert_eq!(dst, [quit(4), quit(5), quit(6), quit(7)]);
    }

    #[test]
    fn read_yields_unknown_for_overwritten_events() {
        let mut ring = EventsRing::new(4);
        for i in 0..8 {
            ring.push_back(quit(i));
        }

        // Logical stream: [?, ?, ?, ?, 4, 5, 6, 7]. Reading from index 2 yields two `Unknown`
        // entries followed by the first two resident events.
        let mut dst: [Event; 4] = unknowns();
        let n = ring.read(2, &mut dst);

        assert_eq!(n, 4);
        assert!(is_unknown(&dst[0]));
        assert!(is_unknown(&dst[1]));
        assert_eq!(dst[2], quit(4));
        assert_eq!(dst[3], quit(5));
    }

    #[test]
    fn read_handles_unknown_prefix_and_wrapped_resident_events() {
        let mut ring = EventsRing::new(4);
        for i in 0..7 {
            ring.push_back(quit(i));
        }

        let mut dst: [Event; 8] = unknowns();
        let n = ring.read(0, &mut dst);

        assert_eq!(n, 7);
        assert!(dst[..3].iter().all(is_unknown));
        assert_eq!(&dst[3..7], &[quit(3), quit(4), quit(5), quit(6)]);
    }

    #[test]
    fn read_beyond_head_returns_nothing() {
        let mut ring = EventsRing::new(4);
        ring.push_back(quit(0));

        let mut dst: [Event; 4] = unknowns();
        let n = ring.read(2, &mut dst);

        assert_eq!(n, 0);
    }

    #[test]
    fn read_partially_populated_ring_stops_at_head() {
        // The ring has fewer resident events than `dst` can hold; `read` must stop at the head of
        // the stream rather than yielding stale buffer contents.
        let mut ring = EventsRing::new(4);
        ring.push_back(quit(0));
        ring.push_back(quit(1));

        let mut dst: [Event; 4] = unknowns();
        let n = ring.read(0, &mut dst);

        assert_eq!(n, 2);
        assert_eq!(dst[0], quit(0));
        assert_eq!(dst[1], quit(1));
    }

    #[test]
    fn read_empty_ring_returns_nothing() {
        let ring = EventsRing::new(4);

        let mut dst: [Event; 4] = unknowns();
        let n = ring.read(0, &mut dst);

        assert_eq!(n, 0);
    }

    #[test]
    fn wraps_correctly_after_multiple_capacities() {
        // Push more than two full ring buffers' worth of events and confirm the resident window
        // and index arithmetic still line up.
        let mut ring = EventsRing::new(4);
        for i in 0..13 {
            ring.push_back(quit(i));
        }

        // head = 13, tail = 9: resident events are 9..13.
        let mut dst: [Event; 4] = unknowns();
        let n = ring.read(9, &mut dst);

        assert_eq!(n, 4);
        assert_eq!(dst, [quit(9), quit(10), quit(11), quit(12)]);
    }

    #[test]
    fn capacity_is_rounded_up_to_next_power_of_two() {
        assert_eq!(EventsRing::new(1).capacity(), 1);
        assert_eq!(EventsRing::new(3).capacity(), 4);
        assert_eq!(EventsRing::new(5).capacity(), 8);
        assert_eq!(EventsRing::new(6).capacity(), 8);
        assert_eq!(EventsRing::new(8).capacity(), 8);
        assert_eq!(EventsRing::new(9).capacity(), 16);
    }

    #[test]
    fn non_power_of_two_capacity_is_usable() {
        // `new(3)` rounds up to a capacity of 4, and the ring must still behave correctly.
        let mut ring = EventsRing::new(3);
        assert_eq!(ring.capacity(), 4);

        for i in 0..6 {
            ring.push_back(quit(i));
        }

        // head = 6, capacity = 4, tail = 2: resident events are 2..6.
        let mut dst: [Event; 4] = unknowns();
        let n = ring.read(2, &mut dst);

        assert_eq!(n, 4);
        assert_eq!(dst, [quit(2), quit(3), quit(4), quit(5)]);
    }

    #[test]
    fn read_does_not_mutate_the_ring() {
        // `read` takes `&self`: repeated reads from the same index must return identical results.
        let mut ring = EventsRing::new(4);
        for i in 0..6 {
            ring.push_back(quit(i));
        }

        let mut a: [Event; 4] = unknowns();
        let mut b: [Event; 4] = unknowns();

        let n_a = ring.read(2, &mut a);
        let n_b = ring.read(2, &mut b);

        assert_eq!(n_a, n_b);
        assert_eq!(a, b);
        assert_eq!(ring.stream_size(), 6);
    }

    #[test]
    fn iterator_returns_none_for_an_empty_ring() {
        let ring = EventsRing::new(4);
        let mut cursor = EventsRingCursor::new();
        let mut iterator = EventsRingCursorIterator::<_, 2>::new(&mut cursor, &ring);

        assert_eq!(iterator.next(), None);
    }

    #[test]
    #[should_panic(expected = "event ring iterator block size must be greater than zero")]
    fn iterator_rejects_zero_sized_blocks() {
        let ring = EventsRing::new(4);
        let mut cursor = EventsRingCursor::new();

        let _ = EventsRingCursorIterator::<_, 0>::new(&mut cursor, &ring);
    }

    #[test]
    fn iterator_yields_events_across_block_boundaries_in_order() {
        let mut ring = EventsRing::new(8);
        for i in 0..7 {
            ring.push_back(quit(i));
        }
        let mut cursor = EventsRingCursor::new();

        let events: Vec<_> = cursor.iter::<_, 3>(&ring).collect();

        assert_eq!(events, (0..7).map(quit).collect::<Vec<_>>());
    }

    #[test]
    fn iterator_refills_only_at_block_boundaries() {
        let mut inner = EventsRing::new(8);
        for i in 0..7 {
            inner.push_back(quit(i));
        }
        let ring = RecordingRing {
            inner,
            reads: RefCell::new(Vec::new()),
        };
        let mut cursor = EventsRingCursor::new();

        let events: Vec<_> = cursor.iter::<_, 3>(&ring).collect();

        assert_eq!(events, (0..7).map(quit).collect::<Vec<_>>());
        assert_eq!(*ring.reads.borrow(), vec![(0, 3), (3, 3), (6, 3), (7, 3)]);
    }

    #[test]
    fn iterator_stops_at_head_and_can_resume_from_same_cursor() {
        let mut ring = EventsRing::new(8);
        ring.push_back(quit(0));
        ring.push_back(quit(1));
        let mut cursor = EventsRingCursor::new();

        {
            let mut iterator = cursor.iter::<_, 8>(&ring);
            assert_eq!(iterator.next(), Some(quit(0)));
            assert_eq!(iterator.next(), Some(quit(1)));
            assert_eq!(iterator.next(), None);
        }

        ring.push_back(quit(2));
        let remaining: Vec<_> = cursor.iter::<_, 2>(&ring).collect();

        assert_eq!(remaining, vec![quit(2)]);
    }

    #[test]
    fn iterator_only_advances_cursor_for_yielded_events() {
        let mut ring = EventsRing::new(4);
        for i in 0..3 {
            ring.push_back(quit(i));
        }
        let mut cursor = EventsRingCursor::new();

        {
            let mut iterator = cursor.iter::<_, 8>(&ring);
            assert_eq!(iterator.next(), Some(quit(0)));
        }

        let remaining: Vec<_> = cursor.iter::<_, 8>(&ring).collect();

        assert_eq!(remaining, vec![quit(1), quit(2)]);
    }

    #[test]
    fn iterator_yields_unknown_for_events_overwritten_before_consumption() {
        let mut ring = EventsRing::new(4);
        for i in 0..6 {
            ring.push_back(quit(i));
        }
        let mut cursor = EventsRingCursor::new();

        let events: Vec<_> = cursor.iter::<_, 3>(&ring).collect();

        assert_eq!(events.len(), 6);
        assert!(is_unknown(&events[0]));
        assert!(is_unknown(&events[1]));
        assert_eq!(&events[2..], &[quit(2), quit(3), quit(4), quit(5)]);
    }

    #[test]
    fn iterator_preserves_independent_cursors() {
        let mut ring = EventsRing::new(4);
        ring.push_back(quit(0));
        ring.push_back(quit(1));
        let mut first_cursor = EventsRingCursor::new();
        let mut second_cursor = EventsRingCursor::new();

        assert_eq!(
            first_cursor.iter::<_, 1>(&ring).collect::<Vec<_>>(),
            vec![quit(0), quit(1)]
        );
        assert_eq!(
            second_cursor.iter::<_, 1>(&ring).collect::<Vec<_>>(),
            vec![quit(0), quit(1)]
        );
    }
}
