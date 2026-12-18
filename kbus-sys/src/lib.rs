#![allow(
    non_upper_case_globals,
    non_camel_case_types,
    non_snake_case,
    clippy::absolute_paths,
    clippy::allow_attributes_without_reason,
    reason = "bindgen preserves C names and emits qualified paths and allow attributes"
)]
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::manual_div_ceil,
    clippy::missing_safety_doc,
    clippy::multiple_unsafe_ops_per_block,
    clippy::ptr_offset_with_cast,
    clippy::undocumented_unsafe_blocks,
    clippy::useless_transmute,
    reason = "bindgen generates the raw C bitfield accessors for K-Bus terminal metadata"
)]

include!("bindings.rs");
