import XCTest

@testable import NeverlightMail

final class FolderTreeTests: XCTestCase {
    private func folder(_ id: String, parent: String? = nil, unread: UInt32 = 0) -> FolderInfo {
        FolderInfo(
            name: id,
            path: id,
            unreadCount: unread,
            totalCount: 0,
            mailboxId: id,
            accountId: "a1",
            role: nil,
            sortOrder: 0,
            parentId: parent
        )
    }

    private func shape(_ nodes: [FolderNode]) -> [String] {
        nodes.map { node in
            let kids = node.children.map { "(" + shape($0).joined(separator: " ") + ")" } ?? ""
            return node.folder.mailboxId + kids
        }
    }

    func testChildrenNestUnderTheirParentInListOrder() {
        let tree = FolderNode.tree([
            folder("inbox"),
            folder("archives"),
            folder("2025", parent: "archives"),
            folder("gmail"),
            folder("all-mail", parent: "gmail"),
            folder("starred", parent: "gmail"),
        ])
        XCTAssertEqual(shape(tree), ["inbox", "archives(2025)", "gmail(all-mail starred)"])
    }

    func testLeafFoldersHaveNoChildrenList() {
        let tree = FolderNode.tree([folder("inbox")])
        XCTAssertNil(tree.first?.children)
    }

    func testFolderWithMissingParentIsTopLevel() {
        let tree = FolderNode.tree([folder("child", parent: "gone")])
        XCTAssertEqual(shape(tree), ["child"])
    }

    func testParentCycleKeepsEveryFolderOnce() {
        let tree = FolderNode.tree([
            folder("inbox"),
            folder("a", parent: "b"),
            folder("b", parent: "a"),
        ])
        XCTAssertEqual(shape(tree), ["inbox", "a", "b"])
    }

    func testSubtreeUnreadCountsEveryNestedFolder() {
        let tree = FolderNode.tree([
            folder("gmail", unread: 1),
            folder("starred", parent: "gmail", unread: 2),
            folder("old", parent: "starred", unread: 4),
            folder("inbox", unread: 8),
        ])
        XCTAssertEqual(tree.map(\.subtreeUnread), [7, 8])
    }
}
