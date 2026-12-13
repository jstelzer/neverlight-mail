import SwiftUI

/// The auto-reply sheet (#178): on or off, the first day away and the day
/// back (local days; none: from now, until turned off), the subject (blank:
/// the server's) and the text. Save stays open with the reason when the
/// server refuses.
struct AutoReplyView: View {
    @Bindable var state: MailState
    let sheet: AutoReplySheet
    @State private var form: AutoReplyForm

    init(state: MailState, sheet: AutoReplySheet) {
        self.state = state
        self.sheet = sheet
        _form = State(initialValue: sheet.form)
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    Toggle("Reply automatically", isOn: replying)
                }
                Section("When") {
                    day("Starting on a day", date: $form.firstDayAway, picker: "First day away", default: .now)
                    day(
                        "Until a day", date: $form.dayBack, picker: "Back on",
                        default: Calendar.current.date(byAdding: .day, value: 7, to: .now) ?? .now)
                }
                Section("Reply") {
                    TextField("Subject", text: $form.subject, prompt: Text("The server's"))
                    TextEditor(text: $form.text)
                        .frame(minHeight: 140)
                }
                if let error = current.error {
                    Section {
                        Text(error).foregroundStyle(.red)
                    }
                }
            }
            .formStyle(.grouped)
            .disabled(saving)
            .navigationTitle("Auto-reply: \(sheet.label)")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(saving ? "Saving…" : "Save") {
                        state.requestSaveAutoReply(form)
                    }
                    .disabled(saving)
                }
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") {
                        state.autoReplySheet = nil
                    }
                    .disabled(saving)
                }
            }
        }
        #if os(macOS)
        .frame(minWidth: 460, minHeight: 520)
        #endif
        .interactiveDismissDisabled(saving)
    }

    /// The sheet as the state has it now (its phase and error change).
    private var current: AutoReplySheet {
        state.autoReplySheet ?? sheet
    }

    private var saving: Bool {
        current.phase == .saving
    }

    private var replying: Binding<Bool> {
        Binding(
            get: { form.reply == .on },
            set: { form.reply = $0 ? .on : .off }
        )
    }

    /// A day that may be unset: a toggle, and the picker while it's on.
    @ViewBuilder
    private func day(_ label: String, date: Binding<Date?>, picker: String, default start: Date) -> some View {
        Toggle(
            label,
            isOn: Binding(
                get: { date.wrappedValue != nil },
                set: { date.wrappedValue = $0 ? start : nil }
            ))
        if let set = date.wrappedValue {
            DatePicker(
                picker,
                selection: Binding(get: { set }, set: { date.wrappedValue = $0 }),
                displayedComponents: .date
            )
        }
    }
}
