// SPDX-License-Identifier: MPL-2.0
//! K0 (docs/THINK-2026-12-07-netdial-holder-rule.md §1; relay 870 item 1): a
//! spawnable module's boot entry, and the only way to name one.
//!
//! A [`SpawnModule`] is built here alone, from one Limine module entry: its
//! path and its bytes are that entry's, so a process's identity and its code
//! can't come from two entries. Its fields are private, so no other kernel
//! code can assemble one from a path and some bytes. The identity it gives,
//! [`ModuleIdentity::Loaded`](crate::sched::process::ModuleIdentity), holds a
//! [`LoadedPath`], which also only this module makes. So `Loaded(path)` always
//! names the entry the bytes beside it came from. A source test in xtask
//! (`spawn_module_is_built_only_here`) holds this.

use crate::sched::process::ModuleIdentity;

/// A spawnable module's boot entry (`/modules/neo-<name>`, exactly).
#[derive(Clone, Copy)]
pub struct SpawnModule {
    path: &'static str,
    bytes: &'static [u8],
}

/// The exact path of a boot-module entry the kernel loaded a process from.
/// Only [`SpawnModule::identity`] makes one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoadedPath(&'static str);

impl LoadedPath {
    pub fn as_str(self) -> &'static str {
        self.0
    }
}

impl SpawnModule {
    /// The one constructor: path and bytes from the same entry. Limine
    /// module data lives for the kernel's lifetime in HHDM-mapped memory.
    fn from_entry(entry: &'static limine::file::File) -> Self {
        let data = entry.data();
        Self {
            path: entry.path(),
            // SAFETY: Limine documents that module data lives for the
            // kernel's entire lifetime.
            bytes: unsafe { core::slice::from_raw_parts(data.as_ptr(), data.len()) },
        }
    }

    pub fn path(&self) -> &'static str {
        self.path
    }

    pub fn bytes(&self) -> &'static [u8] {
        self.bytes
    }

    /// The identity of a process loaded from this entry.
    pub fn identity(&self) -> ModuleIdentity {
        ModuleIdentity::Loaded(LoadedPath(self.path))
    }
}

/// The spawnable module `name`, by exact path (`/modules/neo-<name>`). With
/// `model-boot-module` through the registry, which never lends a consumable
/// `/models/` module.
pub fn find(name: &str) -> Option<SpawnModule> {
    #[cfg(feature = "model-boot-module")]
    let entry = crate::boot_modules::find_spawn_entry(name)?;
    #[cfg(not(feature = "model-boot-module"))]
    let entry = *crate::MODULE_REQUEST
        .response()?
        .modules()
        .iter()
        .find(|m| crate::is_spawn_module_path(m.path(), name))?;
    Some(SpawnModule::from_entry(entry))
}
