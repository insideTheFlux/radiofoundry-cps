// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux

//! The codeplug as data: channels, zones, contacts, groups and settings, and how they are laid out in the
//! radio's image. No serial port and no GUI in this crate, so everything in it is unit tested on the host.
//! Formats follow RadioFoundry's `docs/spec/` (open-firmware-cps.md 7).

pub mod bulk;
pub mod chirp;
pub mod chirp_img;
mod counted;
pub mod compare;
pub mod csv;
pub mod detect;
pub mod diff;
pub mod fields;
pub mod freqs;
pub mod g77;
pub mod iddb;
mod iddb_compact;
pub mod image;
pub mod kv;
pub mod merge;
pub mod model;
pub mod modes;
pub mod order;
pub mod problems;
pub mod qdmr;
mod qdmr_modes;
pub mod radio_keys;
pub mod radioid;
pub mod regions;
pub mod records;
pub mod satellites;
pub mod sheet;
pub mod stock_dm32;
pub mod stock_tyt;
pub mod systems;
pub mod unused;
pub mod yaml;

pub use image::Image;
pub use model::Codeplug;
