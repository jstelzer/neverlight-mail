import SwiftUI

/// The sheet naming a new folder, or renaming one (#331). It stays open with
/// the reason when the folder can't be made or renamed.
struct FolderNameView: View {
    @Bindable var state: MailState
    let sheet: FolderSheet
    @State private var name: String
    @FocusState private var nameFocused: Bool

    init(state: MailState, sheet: FolderSheet) {
        self.state = state
        self.sheet = sheet
        _name = State(initialValue: sheet.startingName)
    }

    var body: some View {
        NavigationStack {
            Form {
                TextField("Name", text: $name)
                    .focused($nameFocused)
                    .onSubmit(save)
                if let error = current.error {
                    Text(error).foregroundStyle(.red)
                }
            }
            .formStyle(.grouped)
            .disabled(saving)
            .navigationTitle(sheet.title)
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(current.button, action: save)
                        .disabled(saving || blank)
                }
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") {
                        state.folderSheet = nil
                    }
                    .disabled(saving)
                }
            }
        }
        .onAppear { nameFocused = true }
        .interactiveDismissDisabled(saving)
        #if os(macOS)
        .frame(width: 360, height: 180)
        #endif
    }

    /// The sheet as the state has it now: its phase and error change.
    private var current: FolderSheet {
        guard let open = state.folderSheet, open.id == sheet.id else { return sheet }
        return open
    }

    private var saving: Bool {
        current.phase == .saving
    }

    private var blank: Bool {
        name.trimmingCharacters(in: .whitespaces).isEmpty
    }

    private func save() {
        guard !blank else { return }
        state.requestSaveFolder(named: name)
    }
}
