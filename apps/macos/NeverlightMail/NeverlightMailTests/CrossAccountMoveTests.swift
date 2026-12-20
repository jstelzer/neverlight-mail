import XCTest

@testable import NeverlightMail

extension MailStore {
    fileprivate func seed(folders: [String: [FolderInfo]]) {
        foldersByAccount = folders
    }
}

/// A move stays in the message's account (#332), also when two accounts use
/// the same mailbox IDs, which JMAP allows.
@MainActor
final class CrossAccountMoveTests: XCTestCase {
    private func folder(_ id: String, account: String, role: String? = nil) -> FolderInfo {
        FolderInfo(
            name: id, path: id, unreadCount: 0, totalCount: 1, mailboxId: id, accountId: account,
            role: role, sortOrder: 0, rights: ffi_all_rights())
    }

    private func message(account: String) -> MessageInfo {
        MessageInfo(
            id: "\(account)-m", emailId: "m", subject: "s", from: "a@example.com", to: "b@example.com",
            date: "", isRead: true, isStarred: false, hasAttachments: false, messageCount: 1,
            unreadCount: 0, participants: "a", timestamp: 0, mailboxId: "inbox", accountId: account,
            threadId: "m", messageId: nil, inReplyTo: nil)
    }

    private func stateWithTwoAccounts() async -> MailState {
        let state = MailState()
        let folders = Dictionary(
            uniqueKeysWithValues: ["a", "b"].map { account in
                (
                    account,
                    [
                        folder("inbox", account: account, role: "inbox"), folder("work", account: account),
                        folder("trash", account: account, role: "trash"),
                    ]
                )
            })
        await state.store.seed(folders: folders)
        state.foldersByAccount = folders
        return state
    }

    func testAMoveToAnotherAccountIsRefusedAndSendsNothing() async {
        let state = await stateWithTwoAccounts()
        let mail = message(account: "a")
        state.messages = [mail]

        // "inbox" is also the message's own mailbox ID, in the other account.
        for id in ["work", "inbox"] {
            state.status = ""
            await state.moveMessage(mail, to: folder(id, account: "b"))

            XCTAssertEqual(state.status, "Cannot move messages between accounts")
            // A move that was tried fails here (no session) with an alert.
            XCTAssertFalse(state.showActionError)
            XCTAssertEqual(state.messages, [mail])
        }
        state.cancelReconnectTasks()
    }

    func testADropOnAnotherAccountsFolderSpringsBackAndSaysWhy() async {
        let state = await stateWithTwoAccounts()
        let mail = message(account: "a")

        for id in ["work", "inbox"] {
            state.status = ""
            XCTAssertFalse(state.acceptDrop(of: [mail], on: folder(id, account: "b")))
            XCTAssertEqual(state.status, "Cannot move messages between accounts")
        }
        XCTAssertFalse(state.acceptDrop(of: [mail], on: folder("inbox", account: "a")), "already there")
    }

    func testADeleteUsesTheMessagesOwnTrash() async {
        let state = await stateWithTwoAccounts()
        for account in ["a", "b"] {
            let mail = message(account: account)
            let trash = await state.store.trashFolder(for: mail)
            XCTAssertEqual(trash?.accountId, account)
            let refusal = await state.store.deleteRefusal(mail)
            XCTAssertNil(refusal)
        }
    }
}
