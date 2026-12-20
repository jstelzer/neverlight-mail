import Foundation

/// Creating, renaming and deleting folders (#331), from the sidebar.
extension MailState {
    /// The account header's button: a top-level folder, if it allows one.
    func requestNewFolder(_ accountId: String) {
        Task { await openNewFolder(accountId) }
    }

    func openNewFolder(_ accountId: String) async {
        do {
            if let refusal = try await store.topLevelFolderRefusal(accountId: accountId) {
                status = refusal
                return
            }
            folderSheet = FolderSheet(accountId: accountId, action: .create(parent: nil))
        } catch {
            status = "Can't add a folder: \(errorMessage(error))"
        }
    }

    /// The sheet's button: create or rename with the name typed.
    func requestSaveFolder(named name: String) {
        guard var sheet = folderSheet, sheet.phase == .editing else { return }
        sheet.phase = .saving
        sheet.error = nil
        folderSheet = sheet
        enqueueMailboxMutation { await self.saveFolder(sheet, named: name) }
    }

    func saveFolder(_ saving: FolderSheet, named name: String) async {
        do {
            switch saving.action {
            case .create(let parent):
                try await store.createFolder(accountId: saving.accountId, name: name, parentId: parent?.mailboxId)
                // Or the new folder would be hidden in a collapsed parent.
                if let parent { expandedFolders.insert(parent.id) }
            case .rename(let folder):
                try await store.renameFolder(folder, to: name)
            }
            if folderSheet?.id == saving.id { folderSheet = nil }
            await foldersChanged(accountId: saving.accountId)
        } catch {
            var failed = saving
            failed.phase = .editing
            failed.error = errorMessage(error)
            if folderSheet?.id == saving.id { folderSheet = failed }
            await handleFailure(error, accountId: saving.accountId, doing: .Action, reason: "folder-save")
        }
    }

    func requestDeleteFolder(_ folder: FolderInfo) {
        enqueueMailboxMutation { await self.deleteFolder(folder) }
    }

    func deleteFolder(_ folder: FolderInfo) async {
        // Before it goes: a refresh that finds the selected folder gone
        // reports that as an error.
        if selectedFolder == folder {
            selectedFolder = foldersByAccount[folder.accountId]?.first { $0.role == "inbox" }
        }
        status = "Deleting \(folder.name)…"
        do {
            try await store.deleteFolder(folder)
            setTransientStatus("Deleted \(folder.name)")
            await foldersChanged(accountId: folder.accountId)
        } catch {
            let message = errorMessage(error)
            // Some of its mail may have moved to Trash already.
            await foldersChanged(accountId: folder.accountId)
            status = "Couldn't delete \(folder.name): \(message)"
            presentActionError(title: "Couldn't delete \(folder.name)", message: message, retry: nil)
            await handleFailure(error, accountId: folder.accountId, doing: .Action, reason: "folder-delete")
        }
    }

    /// The account's folders as the server has them now, then a refresh for
    /// the mail. The folders first: the refresh tells new mail from unread
    /// counts going up, and mail moved to Trash isn't new.
    private func foldersChanged(accountId: String) async {
        foldersByAccount = await store.fetchFoldersWithReconnect(only: accountId)
        await enqueueRefresh(force: true, accountId: accountId)
    }
}

/// The open sheet naming a folder.
struct FolderSheet: Identifiable, Equatable {
    let id = UUID()
    let accountId: String
    let action: Action
    var phase: Phase = .editing
    /// Why the last try didn't work.
    var error: String?

    enum Action: Equatable {
        /// In `parent`, or at the top level.
        case create(parent: FolderInfo?)
        case rename(FolderInfo)
    }

    enum Phase: Equatable {
        case editing
        case saving
    }

    var title: String {
        switch action {
        case .create(nil): "New Folder"
        case .create(let parent?): "New Folder in \(parent.name)"
        case .rename(let folder): "Rename \(folder.name)"
        }
    }

    /// The name the field starts with.
    var startingName: String {
        switch action {
        case .create: ""
        case .rename(let folder): folder.name
        }
    }

    var button: String {
        switch (action, phase) {
        case (.create, .editing): "Create"
        case (.create, .saving): "Creating…"
        case (.rename, .editing): "Rename"
        case (.rename, .saving): "Renaming…"
        }
    }
}
