import SwiftUI

/// When an opened conversation is marked read (#325). The choice is this
/// device's own, kept in UserDefaults by core's key; the choices, the
/// default, the labels and the delays are core's (FFI `ffi_mark_read_*`).
struct MarkReadPreferences {
    private let defaults: UserDefaults
    private static let key = "markRead.choice"

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
    }

    /// The stored choice; core's default when none is stored or it's unknown.
    var choice: FfiMarkRead {
        get { ffi_mark_read_from_key(defaults.string(forKey: Self.key) ?? "") }
        nonmutating set { defaults.set(ffi_mark_read_key(newValue).toString(), forKey: Self.key) }
    }

    /// Every choice, in core's order.
    static var choices: [FfiMarkRead] {
        (0..<ffi_mark_read_count()).map { ffi_mark_read_at($0) }
    }
}

extension MailState {
    /// How long an opened row waits before it's marked read: none if it has
    /// nothing unread or the choice is never.
    nonisolated static func markReadWait(_ choice: FfiMarkRead, unreadCount: UInt32) -> Duration? {
        guard unreadCount > 0, let ms = ffi_mark_read_delay_ms(choice) else { return nil }
        return .milliseconds(Int64(ms))
    }

    func setMarkRead(_ choice: FfiMarkRead) {
        markReadChoice = choice
        markReadPreferences.choice = choice
    }
}

/// Settings → Reading (macOS tab, iOS row).
struct ReadingSettingsView: View {
    @Bindable var state: MailState

    private var choice: Binding<FfiMarkRead> {
        Binding(get: { state.markReadChoice }, set: { state.setMarkRead($0) })
    }

    var body: some View {
        Form {
            Section {
                Picker("Mark opened conversations read", selection: choice) {
                    ForEach(MarkReadPreferences.choices, id: \.self) { option in
                        Text(ffi_mark_read_label(option).toString()).tag(option)
                    }
                }
            } footer: {
                Text("A conversation you open stays unread until then, if it's still open. This device's own choice.")
            }
            #if os(macOS)
            DefaultMailAppSection()
            #endif
        }
        .formStyle(.grouped)
    }
}
