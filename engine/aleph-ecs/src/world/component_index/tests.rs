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

use std::ptr::NonNull;

use aleph_gen_arena::HandleType;

use crate::component::{ComponentDescription, ComponentId};
use crate::entity::EntityHandle;
use crate::world::component_index::{ComponentArchetypeRecord, ComponentIndex};

fn description_with_id(id: u32) -> ComponentDescription {
    ComponentDescription {
        id: ComponentId(id),
        size: 8,
        align: 8,
        name: crate::nstr::nstr!("test"),
        destructor: None,
    }
}

unsafe extern "C" fn noop_destructor(_ptr: NonNull<()>, _count: u64) {}

#[test]
fn new_creates_empty_index() {
    let index = ComponentIndex::new();

    assert!(index.get(ComponentId(0)).is_none());
    assert!(index.get(ComponentId(1)).is_none());
}

#[test]
fn push_assigns_index_matching_id() {
    let mut index = ComponentIndex::new();

    // The supplied descriptions carry IDs that do not match their eventual position in the index.
    let a = description_with_id(999);
    let b = description_with_id(999);

    // `push` assigns the ID from the index position and must return that assigned ID.
    let id_a = index.push(&a);
    let id_b = index.push(&b);

    assert_eq!(id_a, ComponentId(0));
    assert_eq!(id_b, ComponentId(1));

    // The stored descriptions must have their `id` field rewritten to match the assigned index,
    // so that lookups keyed on `desc.id` agree with the index position.
    assert_eq!(index.get(ComponentId(0)).unwrap().desc.id, ComponentId(0));
    assert_eq!(index.get(ComponentId(1)).unwrap().desc.id, ComponentId(1));
}

#[test]
fn push_assigns_sequential_ids_across_many_entries() {
    let mut index = ComponentIndex::new();
    let desc = description_with_id(0);

    for expected in 0..16u32 {
        let id = index.push(&desc);
        assert_eq!(id, ComponentId(expected));
    }
}

#[test]
fn push_preserves_description_fields_except_id() {
    let mut index = ComponentIndex::new();

    let desc = ComponentDescription {
        id: ComponentId(1234),
        size: 42,
        align: 16,
        name: crate::nstr::nstr!("custom"),
        destructor: Some(noop_destructor),
    };

    index.push(&desc);

    let entry = index.get(ComponentId(0)).unwrap();
    assert_eq!(entry.desc.id, ComponentId(0));
    assert_eq!(entry.desc.size, 42);
    assert_eq!(entry.desc.align, 16);
    assert_eq!(entry.desc.name, crate::nstr::nstr!("custom"));
    assert!(std::ptr::fn_addr_eq(
        entry.desc.destructor.unwrap(),
        desc.destructor.unwrap()
    ));
}

#[test]
fn get_returns_none_for_out_of_range() {
    let mut index = ComponentIndex::new();
    index.push(&description_with_id(0));

    // Only a single entry exists at index 0; anything beyond is out of range.
    assert!(index.get(ComponentId(1)).is_none());
    assert!(index.get(ComponentId(u32::MAX)).is_none());
}

#[test]
fn get_returns_entry_for_valid_id() {
    let mut index = ComponentIndex::new();
    index.push(&description_with_id(0));
    index.push(&description_with_id(0));

    assert_eq!(index.get(ComponentId(0)).unwrap().desc.id, ComponentId(0));
    assert_eq!(index.get(ComponentId(1)).unwrap().desc.id, ComponentId(1));
}

#[test]
fn get_mut_returns_none_for_out_of_range() {
    let mut index = ComponentIndex::new();
    index.push(&description_with_id(0));

    assert!(index.get_mut(ComponentId(1)).is_none());
}

#[test]
fn get_mut_allows_mutation() {
    let mut index = ComponentIndex::new();
    index.push(&description_with_id(0));

    let entry = index.get_mut(ComponentId(0)).unwrap();
    entry.singleton = Some(EntityHandle::dangling());

    assert_eq!(
        index.get(ComponentId(0)).unwrap().singleton,
        Some(EntityHandle::dangling())
    );
}

#[test]
fn index_trait_accesses_entry() {
    let mut index = ComponentIndex::new();
    index.push(&description_with_id(0));

    assert_eq!(index[ComponentId(0)].desc.id, ComponentId(0));
}

#[test]
fn index_mut_trait_allows_mutation() {
    let mut index = ComponentIndex::new();
    index.push(&description_with_id(0));

    index[ComponentId(0)].desc.name = crate::nstr::nstr!("renamed");

    assert_eq!(
        index[ComponentId(0)].desc.name,
        crate::nstr::nstr!("renamed")
    );
}

#[test]
#[should_panic]
fn index_trait_panics_for_out_of_range_id() {
    let index = ComponentIndex::new();

    let _ = &index[ComponentId(0)];
}

#[test]
#[should_panic]
fn index_mut_trait_panics_for_out_of_range_id() {
    let mut index = ComponentIndex::new();

    let _ = &mut index[ComponentId(u32::MAX)];
}

#[test]
fn new_entries_have_empty_archetypes_and_no_singleton() {
    let mut index = ComponentIndex::new();
    index.push(&description_with_id(0));

    let entry = index.get(ComponentId(0)).unwrap();
    assert!(entry.archetypes.is_empty());
    assert!(entry.singleton.is_none());
}

#[test]
fn archetype_record_can_be_inserted_and_read() {
    let mut index = ComponentIndex::new();
    index.push(&description_with_id(0));

    let record = ComponentArchetypeRecord { column: 3 };
    index[ComponentId(0)].archetypes.insert(7, record.clone());

    let entry = &index[ComponentId(0)];
    assert_eq!(entry.archetypes.len(), 1);
    assert_eq!(entry.archetypes.get(&7), Some(&record));
}
