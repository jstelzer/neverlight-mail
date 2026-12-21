import Foundation

/// The sorting rules (#339) as Settings edits them: core's rules read rule by
/// rule over the bridge (`FfiRules`) and given back through its builder,
/// which checks them. Swift keeps no format of its own.
struct SortingRule: Identifiable, Equatable, Sendable {
    /// For SwiftUI only.
    let id = UUID()
    /// Core's id; blank for a new rule, which core gives one.
    var ruleId: String = ""
    var name: String = ""
    var scope: RuleScope = .allAccounts
    var when: RuleWhen = .all
    var conditions: [RuleCondition] = [RuleCondition()]
    var actions: [RuleAction] = [RuleAction()]

    static func == (lhs: SortingRule, rhs: SortingRule) -> Bool {
        lhs.ruleId == rhs.ruleId && lhs.name == rhs.name && lhs.scope == rhs.scope && lhs.when == rhs.when
            && lhs.conditions == rhs.conditions && lhs.actions == rhs.actions
    }
}

enum RuleScope: Hashable, Sendable {
    case allAccounts
    /// One account as its server names it (`RuleAccount`).
    case account(username: String, serverAccountId: String)
}

enum RuleWhen: Hashable, Sendable {
    case all
    case any
}

struct RuleCondition: Identifiable, Equatable, Sendable {
    let id = UUID()
    var field: ConditionField = .from
    var test: TextTest = .contains
    var value: String = ""
    var check: SenderCheck = .none

    static func == (lhs: RuleCondition, rhs: RuleCondition) -> Bool {
        lhs.field == rhs.field && lhs.test == rhs.test && lhs.value == rhs.value && lhs.check == rhs.check
    }
}

enum ConditionField: Hashable, Sendable, CaseIterable {
    case from, to, subject, listId, senderInContacts

    var label: String {
        switch self {
        case .from: "From"
        case .to: "To or Cc"
        case .subject: "Subject"
        case .listId: "List-Id"
        case .senderInContacts: "Sender is in contacts"
        }
    }

    var hasText: Bool { self != .senderInContacts }
}

enum TextTest: Hashable, Sendable {
    case contains, isExactly
}

enum SenderCheck: Hashable, Sendable {
    /// The address alone, which anyone can write.
    case none
    /// And the account's mail server's DMARC pass for its domain.
    case dmarcPass
}

struct RuleAction: Identifiable, Equatable, Sendable {
    let id = UUID()
    var kind: RuleActionKind = .markRead
    /// A mailbox ID in the rule's account, for a move.
    var mailbox: String = ""

    static func == (lhs: RuleAction, rhs: RuleAction) -> Bool {
        lhs.kind == rhs.kind && lhs.mailbox == rhs.mailbox
    }
}

enum RuleActionKind: Hashable, Sendable, CaseIterable {
    case move, markRead, star, stop

    var label: String {
        switch self {
        case .move: "Move to"
        case .markRead: "Mark read"
        case .star: "Star"
        case .stop: "Stop (no later rule)"
        }
    }
}

/// An account as rules name it: the app's account and its server's names.
struct RuleAccount: Identifiable, Hashable, Sendable {
    /// The app's account id.
    let id: String
    let label: String
    let username: String
    let serverAccountId: String

    var scope: RuleScope { .account(username: username, serverAccountId: serverAccountId) }
}

/// What the app knows of the rules.
enum SortingRulesStatus: Equatable, Sendable {
    case notChecked
    /// Looking for them failed; the rules last read still run.
    case failed(String)
    /// No account holds any: a first save picks one.
    case noRules
    /// More than one account holds rules (app account ids): none run.
    case several([String])
    case rules(home: String, [SortingRule])
    /// Not run; a save replaces them.
    case unreadable(home: String, why: String)
    /// From a newer app: neither run nor replaced.
    case newer(home: String, format: UInt32)
}

extension MailStore {
    nonisolated static func sortingRules(_ rules: FfiRules) -> [SortingRule] {
        (0..<rules.rule_count()).map { index in
            let head = rules.rule_head(index)
            return SortingRule(
                ruleId: head.id.toString(),
                name: head.name.toString(),
                scope: scope(head.scope),
                when: head.when == .AnyHolds ? .any : .all,
                conditions: (0..<rules.condition_count(index)).map { condition(rules.condition(index, $0)) },
                actions: (0..<rules.action_count(index)).map { action(rules.action(index, $0)) }
            )
        }
    }

    nonisolated static func builder(_ rules: [SortingRule]) -> FfiRuleSetBuilder {
        let builder = ffi_rule_set_builder()
        for rule in rules {
            builder.add_rule(
                FfiRuleHead(
                    id: RustString(rule.ruleId), name: RustString(rule.name), scope: ffiScope(rule.scope),
                    when: rule.when == .any ? .AnyHolds : .AllHold))
            for condition in rule.conditions {
                builder.add_condition(ffiCondition(condition))
            }
            for action in rule.actions {
                builder.add_action(FfiRuleAction(kind: ffiKind(action.kind), mailbox: RustString(action.mailbox)))
            }
        }
        return builder
    }

    /// Core's problems with the rules, each naming its rule; none: they can
    /// be saved.
    nonisolated static func ruleProblems(_ rules: [SortingRule]) -> [String] {
        builder(rules).builder_problems().map { $0.as_str().toString() }
    }

    private nonisolated static func scope(_ scope: FfiRuleScope) -> RuleScope {
        switch scope {
        case .AllAccounts: .allAccounts
        case .Account(let username, let accountId):
            .account(username: username.toString(), serverAccountId: accountId.toString())
        }
    }

    private nonisolated static func ffiScope(_ scope: RuleScope) -> FfiRuleScope {
        switch scope {
        case .allAccounts: .AllAccounts
        case .account(let username, let serverAccountId):
            .Account(username: RustString(username), account_id: RustString(serverAccountId))
        }
    }

    private nonisolated static func condition(_ c: FfiCondition) -> RuleCondition {
        let field: ConditionField =
            switch c.field {
            case .From: .from
            case .To: .to
            case .Subject: .subject
            case .ListId: .listId
            case .SenderInContacts: .senderInContacts
            }
        return RuleCondition(
            field: field, test: c.test == .Is ? .isExactly : .contains, value: c.value.toString(),
            check: c.check == .DmarcPass ? .dmarcPass : .none)
    }

    private nonisolated static func ffiCondition(_ c: RuleCondition) -> FfiCondition {
        let field: FfiConditionField =
            switch c.field {
            case .from: .From
            case .to: .To
            case .subject: .Subject
            case .listId: .ListId
            case .senderInContacts: .SenderInContacts
            }
        return FfiCondition(
            field: field, test: c.test == .isExactly ? .Is : .Contains, value: RustString(c.value),
            check: c.check == .dmarcPass ? .DmarcPass : .None)
    }

    private nonisolated static func action(_ a: FfiRuleAction) -> RuleAction {
        let kind: RuleActionKind =
            switch a.kind {
            case .Move: .move
            case .MarkRead: .markRead
            case .Star: .star
            case .Stop: .stop
            }
        return RuleAction(kind: kind, mailbox: a.mailbox.toString())
    }

    private nonisolated static func ffiKind(_ kind: RuleActionKind) -> FfiActionKind {
        switch kind {
        case .move: .Move
        case .markRead: .MarkRead
        case .star: .Star
        case .stop: .Stop
        }
    }
}
