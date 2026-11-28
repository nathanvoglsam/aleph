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

use std::borrow::Borrow;
use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};

use super::{TypeLayout, TypeLayoutBuf};
use crate::component::ComponentId;

fn id(value: u32) -> ComponentId {
    ComponentId(value)
}

fn assert_components(layout: &TypeLayout, expected: &[ComponentId]) {
    assert_eq!(layout.as_inner(), expected);
    assert_eq!(layout.len(), expected.len());
    assert_eq!(layout.is_empty(), expected.is_empty());
    assert_eq!(layout.iter().copied().collect::<Vec<_>>(), expected);
    assert_eq!(layout.into_iter().copied().collect::<Vec<_>>(), expected);
}

#[test]
fn buffer_starts_empty_with_all_constructors() {
    let layouts = [
        TypeLayoutBuf::new(),
        TypeLayoutBuf::with_capacity(4),
        TypeLayoutBuf::new_in(std::alloc::Global),
        TypeLayoutBuf::with_capacity_in(4, std::alloc::Global),
        TypeLayoutBuf::default(),
    ];

    for layout in layouts {
        assert_components(&layout, &[]);
    }
}

#[test]
fn add_component_keeps_components_sorted_and_unique() {
    let mut layout = TypeLayoutBuf::new();

    assert!(!layout.add_component_type(id(20)));
    assert!(!layout.add_component_type(id(5)));
    assert!(!layout.add_component_type(id(10)));
    assert_components(&layout, &[id(5), id(10), id(20)]);

    assert!(layout.add_component_type(id(10)));
    assert_components(&layout, &[id(5), id(10), id(20)]);
}

#[test]
fn remove_component_reports_presence_and_preserves_order() {
    let mut layout: TypeLayoutBuf = [id(20), id(5), id(10)].into_iter().collect();

    assert!(layout.remove_component_type(id(10)));
    assert_components(&layout, &[id(5), id(20)]);

    assert!(!layout.remove_component_type(id(10)));
    assert_components(&layout, &[id(5), id(20)]);

    assert!(layout.remove_component_type(id(5)));
    assert!(layout.remove_component_type(id(20)));
    assert_components(&layout, &[]);
    assert!(!layout.remove_component_type(id(5)));
}

#[test]
fn collecting_sorts_and_deduplicates_components() {
    let layout: TypeLayoutBuf = [id(8), id(2), id(8), id(4), id(2)].into_iter().collect();

    assert_components(&layout, &[id(2), id(4), id(8)]);
}

#[test]
fn owned_iterator_yields_sorted_components() {
    let layout: TypeLayoutBuf = [id(7), id(1), id(3)].into_iter().collect();

    assert_eq!(
        layout.into_iter().collect::<Vec<_>>(),
        [id(1), id(3), id(7)]
    );
}

#[test]
fn try_from_vector_accepts_only_sorted_unique_components() {
    let empty = TypeLayoutBuf::try_from(Vec::<ComponentId>::new()).unwrap();
    let valid = TypeLayoutBuf::try_from(vec![id(1), id(4), id(9)]).unwrap();

    assert_components(&empty, &[]);
    assert_components(&valid, &[id(1), id(4), id(9)]);
    assert!(TypeLayoutBuf::try_from(vec![id(4), id(1)]).is_err());
    assert!(TypeLayoutBuf::try_from(vec![id(1), id(1)]).is_err());
    assert!(TypeLayoutBuf::try_from(vec![id(1), id(4), id(1)]).is_err());
}

#[test]
fn from_layout_copies_without_aliasing_source() {
    let source: TypeLayoutBuf = [id(3), id(6), id(9)].into_iter().collect();
    let copy = TypeLayoutBuf::from_layout_in(&source, std::alloc::Global);

    assert_components(&copy, &[id(3), id(6), id(9)]);
    assert_eq!(copy, source);
}

#[test]
fn buffer_converts_to_exact_layout_views() {
    let layout: TypeLayoutBuf = [id(2), id(11)].into_iter().collect();
    let as_ref: &TypeLayout = layout.as_ref();
    let borrowed: &TypeLayout = layout.borrow();

    assert_eq!(as_ref, borrowed);
    assert_components(as_ref, &[id(2), id(11)]);
    assert_eq!(layout.clone(), layout);
}

#[test]
fn buffer_converts_into_boxed_layout() {
    let layout: TypeLayoutBuf = [id(13), id(5)].into_iter().collect();
    let boxed = layout.into_boxed_slice();

    assert_components(&boxed, &[id(5), id(13)]);
}

#[test]
fn layout_rejects_unsorted_and_duplicate_slices() {
    assert!(TypeLayout::from_inner(&[id(1), id(2), id(3)]).is_some());
    assert!(TypeLayout::from_inner(&[id(1), id(3), id(2)]).is_none());
    assert!(TypeLayout::from_inner(&[id(1), id(1), id(2)]).is_none());
}

#[test]
fn empty_layout_has_empty_set_properties() {
    let empty = TypeLayout::empty();
    let populated_components = [id(1)];
    let populated = TypeLayout::from_inner(&populated_components).unwrap();

    assert_components(empty, &[]);
    assert!(!empty.contains_component_type(id(1)));
    assert_eq!(empty.index_of_component_type(id(1)), None);
    assert!(empty.is_subset_of(populated));
    assert!(empty.is_subset_of(empty));
    assert!(empty.is_disjoint_from(populated));
}

#[test]
fn layout_lookup_returns_membership_and_sorted_index() {
    let components = [id(2), id(7), id(15)];
    let layout = TypeLayout::from_inner(&components).unwrap();

    for (index, component) in [id(2), id(7), id(15)].into_iter().enumerate() {
        assert!(layout.contains_component_type(component));
        assert_eq!(layout.index_of_component_type(component), Some(index));
    }

    assert!(!layout.contains_component_type(id(6)));
    assert_eq!(layout.index_of_component_type(id(6)), None);
}

#[test]
fn subset_check_covers_equality_empty_and_partial_matches() {
    let all_components = [id(1), id(3), id(5), id(8)];
    let equal_components = [id(1), id(3), id(5), id(8)];
    let subset_components = [id(1), id(5)];
    let interleaved_components = [id(3), id(9)];
    let missing_larger_components = [id(8), id(10)];
    let all = TypeLayout::from_inner(&all_components).unwrap();
    let equal = TypeLayout::from_inner(&equal_components).unwrap();
    let subset = TypeLayout::from_inner(&subset_components).unwrap();
    let interleaved = TypeLayout::from_inner(&interleaved_components).unwrap();
    let missing_larger = TypeLayout::from_inner(&missing_larger_components).unwrap();

    assert!(all.is_subset_of(equal));
    assert!(subset.is_subset_of(all));
    assert!(!all.is_subset_of(subset));
    assert!(!interleaved.is_subset_of(all));
    assert!(!missing_larger.is_subset_of(all));
}

#[test]
fn disjoint_check_covers_first_middle_and_last_matches() {
    let components = [id(2), id(6), id(9)];
    let first_match_components = [id(2), id(20)];
    let middle_match_components = [id(1), id(6), id(20)];
    let last_match_components = [id(1), id(9)];
    let no_match_components = [id(3), id(7), id(20)];
    let layout = TypeLayout::from_inner(&components).unwrap();
    let first_match = TypeLayout::from_inner(&first_match_components).unwrap();
    let middle_match = TypeLayout::from_inner(&middle_match_components).unwrap();
    let last_match = TypeLayout::from_inner(&last_match_components).unwrap();
    let no_matches = TypeLayout::from_inner(&no_match_components).unwrap();

    assert!(!layout.is_disjoint_from(first_match));
    assert!(!layout.is_disjoint_from(middle_match));
    assert!(!layout.is_disjoint_from(last_match));
    assert!(layout.is_disjoint_from(no_matches));
    assert!(no_matches.is_disjoint_from(layout));
}

#[test]
fn equality_and_hashing_use_component_ids() {
    fn hash<T: Hash + ?Sized>(value: &T) -> u64 {
        let mut hasher = DefaultHasher::new();
        value.hash(&mut hasher);
        hasher.finish()
    }

    let first: TypeLayoutBuf = [id(2), id(8), id(4)].into_iter().collect();
    let same: TypeLayoutBuf = [id(8), id(2), id(4), id(2)].into_iter().collect();
    let different: TypeLayoutBuf = [id(2), id(8)].into_iter().collect();

    assert_eq!(first, same);
    assert_ne!(first, different);
    assert_eq!(hash(&first), hash(&same));
    assert_eq!(hash(first.as_ref()), hash(same.as_ref()));
}

#[test]
fn borrowed_layout_can_look_up_buffer_in_hash_set() {
    let layout: TypeLayoutBuf = [id(4), id(1)].into_iter().collect();
    let mut layouts = HashSet::new();
    layouts.insert(layout.clone());
    let expected_components = [id(1), id(4)];
    let expected = TypeLayout::from_inner(&expected_components).unwrap();

    assert!(layouts.contains(layout.as_ref()));
    assert!(layouts.contains(expected));
}
