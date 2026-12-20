//! Creating, renaming and deleting folders (#331), and why one can't be, to
//! decide what a menu offers. Bridge code lives in `bridge/folders.rs`.

use super::super::*;
use super::ffi::FfiError;

#[swift_bridge::bridge]
mod ffi_folders {
    // The folder a change made, renamed or deleted. (Not Result<(), FfiError>
    // or Result<String, _>: mod.rs declares those, and a second makes the C
    // header define them twice.)
    #[swift_bridge(swift_repr = "struct")]
    struct FfiFolderChange {
        mailbox_id: String,
    }

    #[swift_bridge(already_declared)]
    enum FfiError {}

    extern "Rust" {
        #[swift_bridge(already_declared)]
        type FfiJmapSession;

        // Each checks the server's folders first; fetch_folders after.
        // `parent_id` None: at the top level.
        async fn create_folder(
            self: &FfiJmapSession,
            name: String,
            parent_id: Option<String>,
        ) -> Result<FfiFolderChange, FfiError>;
        async fn rename_folder(
            self: &FfiJmapSession,
            mailbox_id: String,
            name: String,
        ) -> Result<FfiFolderChange, FfiError>;
        // Its mail goes to Trash, except mail that's in another folder too.
        async fn delete_folder(
            self: &FfiJmapSession,
            mailbox_id: String,
        ) -> Result<FfiFolderChange, FfiError>;
        // Why the account can't have a new top-level folder, or None.
        fn top_level_folder_refusal(self: &FfiJmapSession) -> Option<String>;
    }

    extern "Rust" {
        // Why the folder refuses it, by its rights (FfiFolder.rights) and
        // role, or None.
        fn ffi_subfolder_refusal(rights: u16, folder: String) -> Option<String>;
        fn ffi_rename_refusal(rights: u16, folder: String, role: Option<String>) -> Option<String>;
        fn ffi_delete_folder_refusal(
            rights: u16,
            folder: String,
            role: Option<String>,
        ) -> Option<String>;
    }
}

pub(in crate::bridge) use ffi_folders::FfiFolderChange;
