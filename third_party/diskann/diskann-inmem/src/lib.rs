/*
 * Copyright (c) Microsoft Corporation.
 * Licensed under the MIT license.
 */

#![cfg_attr(docsrs, feature(doc_cfg))]

//! The inmem index for DiskANN.

pub mod num;

mod bitvector;
mod buffer;
mod counters;
mod epoch;
mod freelist;
mod ids;
mod neighbors;
mod prefetch;
mod tag;

pub mod index;

pub mod repr;
pub mod store;

pub use index::Index;

#[cfg(test)]
mod test;

pub use diskann;
pub use diskann_utils;
pub use diskann_vector::distance::Metric;
pub use repr::full::BitByte;
