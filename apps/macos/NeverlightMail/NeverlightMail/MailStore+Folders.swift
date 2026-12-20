import Foundation

/// Creating, renaming and deleting folders (#331, core `folders`). Core
/// checks each against the server's folders and says why it can't be done.
extension MailStore {
    /// Why the account can't have a new top-level folder, or nil.
    func topLevelFolderRefusal(accountId: String) throws -> String? {
        try folderSession(accountId).top_level_folder_refusal()?.toString()
    }

    func createFolder(accountId: String, name: String, parentId: String?) async throws {
        _ = try await folderSession(accountId).create_folder(name, parentId)
    }

    func renameFolder(_ folder: FolderInfo, to name: String) async throws {
        _ = try await folderSession(folder.accountId).rename_folder(folder.mailboxId, name)
    }

    /// Its mail goes to Trash, except mail that's in another folder too.
    func deleteFolder(_ folder: FolderInfo) async throws {
        _ = try await folderSession(folder.accountId).delete_folder(folder.mailboxId)
    }

    private func folderSession(_ accountId: String) throws -> FfiJmapSession {
        guard let session = sessions[accountId] else {
            throw MailStoreError.accountSessionMissing(accountId)
        }
        return session
    }
}

/// What a folder's menu offers, by its rights and role (core's rules).
extension FolderInfo {
    var allowsSubfolders: Bool {
        ffi_subfolder_refusal(rights, name) == nil
    }

    var allowsRename: Bool {
        ffi_rename_refusal(rights, name, role) == nil
    }

    var allowsDelete: Bool {
        ffi_delete_folder_refusal(rights, name, role) == nil
    }

    /// What deleting it does, for the confirmation.
    var deleteWarning: String {
        switch totalCount {
        case 0: "The folder is empty."
        case 1: "Its message moves to Trash, unless it's in another folder too."
        default: "Its \(totalCount) messages move to Trash, except any that are in another folder too."
        }
    }
}
