import SwiftUI

/// Settings → Rules (#339): the sorting rules every Neverlight Mail app
/// shares, kept in one account. The edit is a copy (`draft`); Save checks it
/// with core and writes it over what was loaded, or says another app saved
/// first and shows that.
struct SortingRulesView: View {
    @Bindable var state: MailState
    @State private var draft: [SortingRule] = []
    /// Where a first save keeps them (an app account id).
    @State private var newHome = ""

    var body: some View {
        Form {
            Section {
                Text(
                    "Rules sort new mail arriving in the Inbox, the same in every Neverlight Mail app, "
                        + "but only while one of them is open. Mail they've sorted, or that you move back "
                        + "to the Inbox, isn't sorted again."
                )
                .font(.callout)
                .foregroundStyle(.secondary)
            }
            content
        }
        .formStyle(.grouped)
        .onAppear {
            reset()
            state.requestCheckSortingRules()
        }
        // An edit under way is kept (a refused save shows why; Revert shows
        // what's there now); an untouched one follows what's found.
        .onChange(of: state.sortingRules) { old, _ in
            if draft == Self.rules(in: old) { reset() }
        }
    }

    /// The rules as found, before any edit.
    private var found: [SortingRule] { Self.rules(in: state.sortingRules) }

    private static func rules(in status: SortingRulesStatus) -> [SortingRule] {
        guard case .rules(_, let rules) = status else { return [] }
        return rules
    }

    private var edited: Bool { draft != found }

    private func reset() {
        draft = found
        if newHome.isEmpty { newHome = state.ruleAccounts.first?.id ?? "" }
    }

    @ViewBuilder private var content: some View {
        switch state.sortingRules {
        case .notChecked:
            Section { ProgressView("Looking for the rules…") }
        case .failed(let why):
            Section {
                Text("Couldn't read the rules: \(why)").foregroundStyle(.orange)
                Button("Try Again") { state.requestCheckSortingRules() }
            }
        case .several(let homes):
            Section {
                Text(
                    "More than one account holds sorting rules: "
                        + homes.map(state.ruleAccountLabel).joined(separator: ", ")
                        + ". None of them run. Keep one: delete the message in the Neverlight folder "
                        + "of the others, in another mail app."
                )
                .foregroundStyle(.orange)
                Button("Look Again") { state.requestCheckSortingRules() }
            }
        case .newer(let home, _):
            Section {
                Text(
                    "The rules in \(state.ruleAccountLabel(home)) were saved by a newer Neverlight Mail. "
                        + "They don't run here, and this app can't change them: update it."
                )
                .foregroundStyle(.orange)
            }
        case .unreadable(let home, let why):
            Section {
                Text(
                    "The rules in \(state.ruleAccountLabel(home)) can't be read (\(why)), so they don't run. "
                        + "Saving replaces them."
                )
                .foregroundStyle(.orange)
            }
            editor(home: home)
        case .noRules:
            Section {
                Picker("Keep the rules in", selection: $newHome) {
                    ForEach(state.ruleAccounts) { Text($0.label).tag($0.id) }
                }
            } footer: {
                Text("A message in a folder named Neverlight there holds them. Deleting it deletes the rules.")
            }
            editor(home: newHome)
        case .rules(let home, _):
            Section {
                Text("Kept in \(state.ruleAccountLabel(home)), in its Neverlight folder.")
                    .foregroundStyle(.secondary)
            }
            editor(home: home)
        }
    }

    @ViewBuilder private func editor(home: String) -> some View {
        ForEach($draft) { $rule in
            SortingRuleEditor(
                rule: $rule, state: state,
                move: { offset in moveRule(rule.id, by: offset) },
                delete: { draft.removeAll { $0.id == rule.id } })
        }
        Section {
            Button("Add Rule") { draft.append(SortingRule(name: "Rule \(draft.count + 1)")) }
        }
        let problems = state.ruleProblems(draft)
        if !problems.isEmpty {
            Section("Fix before saving") {
                ForEach(problems, id: \.self) { Text($0).foregroundStyle(.orange) }
            }
        }
        Section {
            if case .failed(let why) = state.rulesSave {
                Text("Not saved: \(why)").foregroundStyle(.orange)
            }
            HStack {
                Button("Revert") { reset() }
                    .disabled(!edited || state.rulesSave == .saving)
                Spacer()
                if state.rulesSave == .saving { ProgressView().controlSize(.small) }
                Button("Save") { state.requestSaveSortingRules(draft, home: home) }
                    .keyboardShortcut(.defaultAction)
                    .disabled(!edited || !problems.isEmpty || home.isEmpty || state.rulesSave == .saving)
            }
        }
    }

    private func moveRule(_ id: UUID, by offset: Int) {
        guard let from = draft.firstIndex(where: { $0.id == id }) else { return }
        let to = from + offset
        guard draft.indices.contains(to) else { return }
        draft.swapAt(from, to)
    }
}

/// One rule: its name, whose mail, its conditions and its actions.
struct SortingRuleEditor: View {
    @Binding var rule: SortingRule
    let state: MailState
    let move: (Int) -> Void
    let delete: () -> Void

    var body: some View {
        Section {
            TextField("Name", text: $rule.name)
            Picker("For mail to", selection: $rule.scope) {
                Text("Every account").tag(RuleScope.allAccounts)
                ForEach(state.ruleAccounts) { Text($0.label).tag($0.scope) }
            }
            Picker("When", selection: $rule.when) {
                Text("All conditions hold").tag(RuleWhen.all)
                Text("Any condition holds").tag(RuleWhen.any)
            }
            ForEach($rule.conditions) { $condition in
                ConditionRow(condition: $condition) { rule.conditions.removeAll { $0.id == condition.id } }
            }
            Button("Add Condition") { rule.conditions.append(RuleCondition()) }
            ForEach($rule.actions) { $action in
                ActionRow(action: $action, targets: state.moveTargets(for: rule.scope)) {
                    rule.actions.removeAll { $0.id == action.id }
                }
            }
            Button("Add Action") { rule.actions.append(RuleAction()) }
            HStack {
                Button("Move Up") { move(-1) }
                Button("Move Down") { move(1) }
                Spacer()
                Button("Delete Rule", role: .destructive, action: delete)
            }
        } header: {
            Text(rule.name.isEmpty ? "Untitled rule" : rule.name)
        }
    }
}

private struct ConditionRow: View {
    @Binding var condition: RuleCondition
    let remove: () -> Void

    var body: some View {
        HStack {
            Picker("If", selection: $condition.field) {
                ForEach(ConditionField.allCases, id: \.self) { Text($0.label).tag($0) }
            }
            .fixedSize()
            if condition.field.hasText {
                Picker("Test", selection: $condition.test) {
                    Text("contains").tag(TextTest.contains)
                    Text("is").tag(TextTest.isExactly)
                }
                .labelsHidden()
                .fixedSize()
                TextField("Text", text: $condition.value)
                    .labelsHidden()
            }
            if condition.field == .from {
                Picker("Sender check", selection: $condition.check) {
                    Text("any sender").tag(SenderCheck.none)
                    Text("verified (DMARC)").tag(SenderCheck.dmarcPass)
                }
                .labelsHidden()
                .fixedSize()
                .help("Verified: your mail server checked the sender's domain. Fastmail accounts only.")
            }
            Button(role: .destructive, action: remove) { Image(systemName: "minus.circle") }
                .buttonStyle(.borderless)
                .help("Remove this condition")
        }
    }
}

private struct ActionRow: View {
    @Binding var action: RuleAction
    let targets: [FolderInfo]
    let remove: () -> Void

    var body: some View {
        HStack {
            Picker("Then", selection: $action.kind) {
                ForEach(RuleActionKind.allCases, id: \.self) { Text($0.label).tag($0) }
            }
            .fixedSize()
            if action.kind == .move {
                Picker("Folder", selection: $action.mailbox) {
                    Text(targets.isEmpty ? "Pick one account for the rule" : "Choose a folder").tag("")
                    ForEach(targets) { Text($0.path).tag($0.mailboxId) }
                }
                .labelsHidden()
            }
            Spacer()
            Button(role: .destructive, action: remove) { Image(systemName: "minus.circle") }
                .buttonStyle(.borderless)
                .help("Remove this action")
        }
    }
}
