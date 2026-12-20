import XCTest

@testable import NeverlightMail

/// Creating, renaming and deleting folders (#331): what the menu offers, and
/// what the sheet and the selection do when the server can't be asked.
@MainActor
final class FolderActionsTests: XCTestCase {
    private func folder(
        _ id: String, role: String? = nil, total: UInt32 = 0, rights: UInt16 = ffi_all_rights()
    ) -> FolderInfo {
        FolderInfo(
            name: id, path: id, unreadCount: 0, totalCount: total, mailboxId: id, accountId: "a",
            role: role, sortOrder: 0, rights: rights)
    }

    func testTheMenuFollowsRightsAndRole() {
        let plain = folder("Work")
        XCTAssertTrue(plain.allowsSubfolders && plain.allowsRename && plain.allowsDelete)

        let inbox = folder("Inbox", role: "inbox")
        XCTAssertTrue(inbox.allowsSubfolders)
        XCTAssertFalse(inbox.allowsRename || inbox.allowsDelete)
        XCTAssertEqual(
            ffi_delete_folder_refusal(inbox.rights, inbox.name, inbox.role)?.toString(),
            "Inbox is a system folder and can't be renamed or deleted")

        let nothing = folder("Shared", rights: 0)
        XCTAssertFalse(nothing.allowsSubfolders || nothing.allowsRename || nothing.allowsDelete)
        XCTAssertEqual(
            ffi_rename_refusal(nothing.rights, nothing.name, nothing.role)?.toString(),
            "You can't rename Shared")
    }

    func testTheWarningSaysHowMuchMailMoves() {
        XCTAssertEqual(folder("Old").deleteWarning, "The folder is empty.")
        XCTAssertTrue(folder("Old", total: 1).deleteWarning.hasPrefix("Its message moves to Trash"))
        XCTAssertTrue(folder("Old", total: 12).deleteWarning.hasPrefix("Its 12 messages move to Trash"))
    }

    func testAFailedSaveKeepsTheSheetOpenWithTheReason() async {
        let state = MailState()
        let sheet = FolderSheet(accountId: "a", action: .create(parent: folder("Work")))
        state.folderSheet = sheet

        await state.saveFolder(sheet, named: "Plans")

        XCTAssertEqual(state.folderSheet?.id, sheet.id)
        XCTAssertEqual(state.folderSheet?.phase, .editing)
        XCTAssertEqual(state.folderSheet?.error, "No active mail session for account a")
        XCTAssertTrue(state.expandedFolders.isEmpty)
        state.cancelReconnectTasks()
    }

    func testAFailedSaveStaysOutOfASheetOpenedSince() async {
        let state = MailState()
        let closed = FolderSheet(accountId: "a", action: .create(parent: nil))
        state.folderSheet = FolderSheet(accountId: "a", action: .rename(folder("Work")))

        await state.saveFolder(closed, named: "Plans")

        XCTAssertNil(state.folderSheet?.error)
        XCTAssertNotEqual(state.folderSheet?.id, closed.id)
        state.cancelReconnectTasks()
    }

    func testDeletingTheSelectedFolderSelectsTheInboxAndAFailureIsShown() async {
        let state = MailState()
        let inbox = folder("Inbox", role: "inbox")
        let old = folder("Old")
        state.foldersByAccount = ["a": [inbox, old]]
        state.selectedFolder = old

        await state.deleteFolder(old)

        XCTAssertEqual(state.selectedFolder, inbox)
        XCTAssertEqual(state.actionErrorTitle, "Couldn't delete Old")
        XCTAssertTrue(state.showActionError)
        state.cancelReconnectTasks()
    }
}
