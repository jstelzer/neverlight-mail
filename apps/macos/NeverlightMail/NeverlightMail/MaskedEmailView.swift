import SwiftUI

/// The Masked Email sheet (#177): a new address for a site, and the
/// account's addresses (what still gets mail first), each with Copy, Edit
/// (its site and note, in the row, #250), Disable or Enable, and Delete,
/// which asks first. For an account signed
/// in before the app asked for Masked Email, the offer of a new sign-in.
struct MaskedEmailView: View {
    @Bindable var state: MailState
    let sheet: MaskedEmailSheet
    @State private var site = ""
    @State private var note = ""
    @State private var deleting: MaskedAddress?

    var body: some View {
        NavigationStack {
            content
                .navigationTitle("Masked Email: \(sheet.label)")
                #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
                #endif
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Close") { state.maskedEmailSheet = nil }
                    }
                }
        }
        #if os(macOS)
        .frame(minWidth: 520, minHeight: 480)
        #endif
        .onChange(of: current.made) {
            site = ""
            note = ""
        }
    }

    @ViewBuilder
    private var content: some View {
        switch state.maskedByAccount[sheet.accountId] ?? .notOffered {
        case .signInAgain:
            signInOffer
        case .notOffered:
            ContentUnavailableView(
                "No Masked Email",
                systemImage: "theatermasks",
                description: Text("This account's server, or its sign-in, doesn't offer Masked Email."))
        case .known(let list):
            addresses(list)
        }
    }

    private var signInOffer: some View {
        VStack(spacing: 16) {
            Text("Sign in again to use Masked Email")
                .font(.headline)
            Text(
                "\(sheet.label) signed in before the app asked for Masked Email. Sign in again with the browser "
                    + "to use it here; mail keeps working either way."
            )
            .multilineTextAlignment(.center)
            .foregroundStyle(.secondary)
            Button("Sign in with browser") {
                state.signInAgainForMaskedEmail(sheet.accountId)
            }
            .buttonStyle(.borderedProminent)
        }
        .padding()
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func addresses(_ list: [MaskedAddress]) -> some View {
        Form {
            Section {
                TextField("Site", text: $site, prompt: Text("example.com, or the sign-up page's address"))
                    .onSubmit(create)
                    #if os(iOS)
                .textInputAutocapitalization(.never)
                .keyboardType(.URL)
                    #endif
                TextField("Note", text: $note, prompt: Text("Optional"))
                    .onSubmit(create)
                Button(current.work == .creating ? "Making…" : "New Address", action: create)
                    .disabled(current.work != .idle)
            } header: {
                Text("New address")
            } footer: {
                Text("It's made on, and copied, ready to paste into the sign-up form.")
            }
            if let error = current.error {
                Section {
                    Text(error).foregroundStyle(.red)
                }
            }
            Section("Addresses") {
                if list.isEmpty {
                    Text("No masked addresses yet.").foregroundStyle(.secondary)
                }
                ForEach(Self.ordered(list, first: current.highlight)) { address in
                    row(address)
                }
            }
        }
        .formStyle(.grouped)
        .confirmationDialog(
            "Delete \(deleting?.email ?? "")?",
            isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }),
            presenting: deleting
        ) { address in
            Button("Delete", role: .destructive) {
                state.requestSetMaskedState(address, to: .deleted)
            }
        } message: { _ in
            Text("Its mail will bounce. You can enable it again later.")
        }
    }

    @ViewBuilder
    private func row(_ address: MaskedAddress) -> some View {
        if current.editing?.id == address.id {
            editRow(address)
        } else {
            addressRow(address)
        }
    }

    private func editRow(_ address: MaskedAddress) -> some View {
        let saving = current.work == .editing(address.id)
        return VStack(alignment: .leading, spacing: 6) {
            TextField("Site", text: editField(\.site), prompt: Text("example.com"))
                .onSubmit(state.requestSaveMaskedEdit)
                #if os(iOS)
            .textInputAutocapitalization(.never)
            .keyboardType(.URL)
                #endif
            TextField("Note", text: editField(\.note), prompt: Text("Optional"))
                .onSubmit(state.requestSaveMaskedEdit)
            HStack {
                Text(address.email).font(.callout).foregroundStyle(.secondary)
                Spacer()
                Button("Cancel", action: state.cancelMaskedEdit)
                    .disabled(saving)
                Button(saving ? "Saving…" : "Save", action: state.requestSaveMaskedEdit)
                    .buttonStyle(.borderedProminent)
                    .disabled(current.work != .idle)
            }
        }
        .disabled(saving)
        .listRowBackground(Color.accentColor.opacity(0.15))
    }

    /// A field of the edit, as the state holds it.
    private func editField(_ field: WritableKeyPath<MaskedEdit, String>) -> Binding<String> {
        Binding(
            get: { state.maskedEmailSheet?.editing?[keyPath: field] ?? "" },
            set: { state.maskedEmailSheet?.editing?[keyPath: field] = $0 })
    }

    private func addressRow(_ address: MaskedAddress) -> some View {
        HStack {
            VStack(alignment: .leading, spacing: 2) {
                Text(address.site ?? "No site given").fontWeight(.semibold)
                Text(address.email).font(.callout).textSelection(.enabled)
                Text(current.work == .changing(address.id) ? "Saving…" : address.state.label)
                    .font(.caption)
                    .foregroundStyle(address.state == .enabled || address.state == .pending ? .secondary : .tertiary)
            }
            Spacer()
            Button("Copy") { state.copyMaskedAddress(address) }
            Button("Edit") { state.startMaskedEdit(address) }
            switch address.state {
            case .enabled, .pending:
                Button("Disable") { state.requestSetMaskedState(address, to: .disabled) }
            case .disabled, .deleted:
                Button("Enable") { state.requestSetMaskedState(address, to: .enabled) }
            }
            if address.state != .deleted {
                Button("Delete…", role: .destructive) { deleting = address }
            }
        }
        .buttonStyle(.borderless)
        .disabled(current.work != .idle)
        .listRowBackground(address.id == current.highlight ? Color.accentColor.opacity(0.15) : nil)
    }

    private func create() {
        guard current.work == .idle else { return }
        state.requestCreateMaskedEmail(site: site, note: note)
    }

    /// The sheet as the state has it now (its work, error and highlight change).
    private var current: MaskedEmailSheet {
        state.maskedEmailSheet ?? sheet
    }

    /// The highlighted address first; then what still gets mail, then
    /// disabled, then deleted; within each by site, then address.
    static func ordered(_ list: [MaskedAddress], first: String?) -> [MaskedAddress] {
        func rank(_ m: MaskedAddress) -> Int {
            if m.id == first { return 0 }
            switch m.state {
            case .enabled, .pending: return 1
            case .disabled: return 2
            case .deleted: return 3
            }
        }
        return list.sorted {
            (rank($0), ($0.site ?? "").lowercased(), $0.email) < (rank($1), ($1.site ?? "").lowercased(), $1.email)
        }
    }
}
