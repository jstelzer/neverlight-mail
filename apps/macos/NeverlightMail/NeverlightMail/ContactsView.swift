import SwiftUI

/// An account's address book (#179): names and addresses, searched as you
/// type (core's rule: an address, or a word of the name, starting with it);
/// Write opens compose to one.
struct ContactsView: View {
    @Bindable var state: MailState
    let sheet: ContactsSheet
    @State private var search = ""
    @FocusState private var searchFocused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Contacts: \(sheet.label)")
                .font(.headline)
            TextField("Search names and addresses", text: $search)
                .textFieldStyle(.roundedBorder)
                .focused($searchFocused)
            content
            HStack {
                Spacer()
                Button("Close") { state.contactsSheet = nil }
                    .keyboardShortcut(.cancelAction)
            }
        }
        .padding()
        .frame(minWidth: 420, minHeight: 420)
        .onAppear { searchFocused = true }
    }

    @ViewBuilder
    private var content: some View {
        if let contacts = sheet.contacts {
            let shown = contacts.filter { $0.matches(search) }
            if shown.isEmpty {
                Text(contacts.isEmpty ? "No contacts in this account's address books." : "No contact matches.")
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                List(shown) { contact in
                    HStack {
                        VStack(alignment: .leading) {
                            if contact.name.isEmpty {
                                Text(contact.email)
                            } else {
                                Text(contact.name)
                                Text(contact.email)
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }
                        }
                        Spacer()
                        Button("Write") {
                            state.write(to: contact, from: sheet.accountId)
                        }
                        .help("New message to \(contact.recipient)")
                    }
                }
            }
        } else {
            ProgressView()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }
}

/// The contacts matching what's typed in a recipient field, under it; a
/// click fills one in.
struct RecipientSuggestions: View {
    @Bindable var state: MailState
    let field: RecipientField

    var body: some View {
        let shown = state.composeSuggestions.under(field)
        if !shown.isEmpty {
            VStack(alignment: .leading, spacing: 2) {
                ForEach(shown) { contact in
                    Button(contact.recipient) {
                        state.chooseRecipient(contact, in: field)
                    }
                    .buttonStyle(.borderless)
                }
            }
            .padding(.leading, 68)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}
