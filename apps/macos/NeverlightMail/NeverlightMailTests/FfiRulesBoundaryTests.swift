import XCTest

@testable import NeverlightMail

/// The sorting rules (#339) across the bridge: every field and action read
/// out of core's set, and an edit given back through core's builder, which
/// names each rule's problems.
final class FfiRulesBoundaryTests: XCTestCase {
    func testFixtureCrosses() throws {
        let rules = ffi_fixture_rules()
        guard case .Rules = rules.rules_state() else { return XCTFail("rules expected") }
        let read = MailStore.sortingRules(rules)
        XCTAssertEqual(read.map(\.ruleId), ["r1", "r2"])
        XCTAssertEqual(read.map(\.name), ["Fixture r1", "Fixture r2"])
        XCTAssertEqual(read[0].scope, .account(username: "me@example.com", serverAccountId: "u1"))
        XCTAssertEqual(read[1].scope, .allAccounts)
        XCTAssertEqual(read[0].when, .all)
        XCTAssertEqual(
            read[0].conditions,
            [
                RuleCondition(field: .from, test: .isExactly, value: "billing@bank.example", check: .dmarcPass),
                RuleCondition(field: .to, test: .contains, value: "me"),
            ])
        XCTAssertEqual(read[1].conditions.map(\.field), [.subject, .listId, .senderInContacts])
        XCTAssertEqual(read[1].conditions[1].value, "announce.example.org")
        XCTAssertEqual(read[0].actions, [RuleAction(kind: .move, mailbox: "m-bank"), RuleAction(kind: .stop)])
        XCTAssertEqual(read[1].actions.map(\.kind), [.markRead, .star])
        XCTAssertEqual(MailStore.ruleProblems(read), [])

        // As Settings gets it.
        let status = MailStore.rulesStatus(rules, home: "a1")
        XCTAssertEqual(status, .rules(home: "a1", read))
    }

    func testEditsAreCheckedByCore() {
        var rule = SortingRule(name: "Bank")
        rule.conditions = []
        rule.actions = [RuleAction(kind: .move, mailbox: "m")]
        XCTAssertEqual(
            MailStore.ruleProblems([rule]),
            [
                "Rule 1 (Bank): the rule has no conditions",
                "Rule 1 (Bank): a move needs the rule to be for one account",
            ])
        rule.conditions = [RuleCondition(field: .senderInContacts)]
        rule.scope = .account(username: "me@example.com", serverAccountId: "u1")
        XCTAssertEqual(MailStore.ruleProblems([rule]), [])
    }

    func testOnlyTheTopLevelNeverlightFolderIsHidden() {
        XCTAssertTrue(ffi_is_rules_folder("Neverlight", "", ""))
        XCTAssertFalse(ffi_is_rules_folder("Neverlight", "parent", ""))
        XCTAssertFalse(ffi_is_rules_folder("Neverlight", "", "archive"))
        XCTAssertFalse(ffi_is_rules_folder("Work", "", ""))
    }
}
