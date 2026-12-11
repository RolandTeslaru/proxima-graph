#![feature(portable_simd)]
mod bitset;
mod blocks;
mod index_vec;

pub mod id;
pub use id::Id;

/// For `id!`: ids are plain integers, so they can be viewed as bytes (`bytemuck`), to write and read them in bulk.
pub use bytemuck;

pub use bitset::{AtomicBitset, Bitset};
pub use blocks::{AtomicBlocks, BlockList, GrowBitset};
pub use index_vec::IndexVec;
