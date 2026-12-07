//! Persisted settings compatible with OpenTaskbar's `settings.json`.
//!
//! Every `DockSettings` property has either a typed field here or a serde alias that feeds one.
//! Unknown fields (and all reference profile properties that the port does not consume) are preserved in
//! `extra`/`DockProfile::extra` so switching between the reference and Rust builds never drops data.

#![allow(unused_imports)]

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::hotkey::{HotkeyBinding, HotkeyChoice};
use serde::de::{Deserializer, Error as DeError, Visitor};
use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Map, Value, json};

// ---- WIP helpers kept from the pre-integration port ----

mod animation;
mod flags;
mod getting_started;
mod helpers;
mod model;
mod schema;
mod validate;

pub use self::animation::*;
pub use self::flags::*;
pub use self::getting_started::*;
pub use self::helpers::*;
pub use self::model::*;
pub use self::schema::*;
pub use self::validate::*;

#[cfg(test)]
#[path = "../tests/unit/settings_tests.rs"]
mod tests;
