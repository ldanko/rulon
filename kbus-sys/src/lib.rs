#![allow(
    non_upper_case_globals,
    non_camel_case_types,
    non_snake_case,
    clippy::absolute_paths,
    clippy::allow_attributes_without_reason,
    reason = "bindgen preserves C names and emits qualified paths and allow attributes"
)]

include!("bindings.rs");
