import PhotosUI
import SwiftUI

struct ComposeView: View {
    @Bindable var state: MailState
    @FocusState private var focusedField: Field?
    #if os(iOS)
    @State private var showFilePicker = false
    @State private var photoPickerItems: [PhotosPickerItem] = []
    #endif

    enum Field: Hashable {
        case to, cc, bcc, subject, body
    }

    /// Return in To or Cc takes the first contact suggested, if any.
    private func chooseFirst(_ field: RecipientField) {
        guard let first = state.composeSuggestions.under(field).first else { return }
        state.chooseRecipient(first, in: field)
    }

    var body: some View {
        VStack(spacing: 0) {
            // Header fields
            VStack(spacing: 8) {
                HStack {
                    Text("From:")
                        .foregroundStyle(.secondary)
                        .frame(width: 60, alignment: .trailing)
                    TextField(state.senderAddress, text: $state.composeFrom)
                        .textFieldStyle(.plain)
                    if !state.senderChoices.isEmpty {
                        Menu {
                            ForEach(state.senderChoices, id: \.self) { address in
                                Button(address) {
                                    state.composeFrom = address
                                    state.composeEdited()
                                }
                            }
                        } label: {
                            Image(systemName: "chevron.down")
                        }
                        .menuStyle(.borderlessButton)
                        // The chevron is the indicator; the style's own made two.
                        .menuIndicator(.hidden)
                        .fixedSize()
                        .help("Choose a sender address")
                    }
                }

                HStack {
                    Text("To:")
                        .foregroundStyle(.secondary)
                        .frame(width: 60, alignment: .trailing)
                    TextField("Recipients", text: $state.composeTo)
                        .textFieldStyle(.plain)
                        .focused($focusedField, equals: .to)
                        .onSubmit { chooseFirst(.to) }
                }
                RecipientSuggestions(state: state, field: .to)

                HStack {
                    Text("Cc:")
                        .foregroundStyle(.secondary)
                        .frame(width: 60, alignment: .trailing)
                    TextField("Recipients", text: $state.composeCc)
                        .textFieldStyle(.plain)
                        .focused($focusedField, equals: .cc)
                        .onSubmit { chooseFirst(.cc) }
                }
                RecipientSuggestions(state: state, field: .cc)

                // Blind copies (#350): sent, never shown to the others.
                HStack {
                    Text("Bcc:")
                        .foregroundStyle(.secondary)
                        .frame(width: 60, alignment: .trailing)
                    TextField("Recipients", text: $state.composeBcc)
                        .textFieldStyle(.plain)
                        .focused($focusedField, equals: .bcc)
                        .onSubmit { chooseFirst(.bcc) }
                }
                RecipientSuggestions(state: state, field: .bcc)

                HStack {
                    Text("Subject:")
                        .foregroundStyle(.secondary)
                        .frame(width: 60, alignment: .trailing)
                    TextField("Subject", text: $state.composeSubject)
                        .textFieldStyle(.plain)
                        .focused($focusedField, equals: .subject)
                }
            }
            .padding()

            Divider()

            // Body
            TextEditor(text: $state.composeBody)
                .font(.body)
                .focused($focusedField, equals: .body)
                .scrollContentBackground(.hidden)
                .padding(8)

            // Attachments
            if !state.composeAttachments.isEmpty {
                Divider()
                ComposeAttachmentsBar(state: state)
            }

            Divider()

            // Toolbar
            HStack {
                Button("Close") {
                    state.isComposing = false
                }
                .keyboardShortcut(.cancelAction)
                .help("Close, keeping the draft")

                Button(role: .destructive) {
                    state.discardCompose()
                } label: {
                    Label("Discard", systemImage: "trash")
                }
                .help("Delete this draft")

                Button {
                    pickFiles()
                } label: {
                    Label("Attach", systemImage: "paperclip")
                }

                #if os(iOS)
                PhotosPicker(
                    selection: $photoPickerItems,
                    matching: .any(of: [.images, .videos]),
                    photoLibrary: .shared()
                ) {
                    Label("Photos", systemImage: "photo")
                }
                #endif

                Spacer()

                if state.isSending {
                    ProgressView()
                        .controlSize(.small)
                        .padding(.trailing, 4)
                }

                Button("Send") {
                    state.requestSendCompose()
                }
                .keyboardShortcut(.defaultAction)
                .disabled(
                    (state.composeTo.isEmpty && state.composeCc.isEmpty && state.composeBcc.isEmpty)
                        || state.isSending)
            }
            .padding()
        }
        #if os(macOS)
        .frame(minWidth: 500, minHeight: 400)
        #endif
        .onAppear {
            focusedField = state.composeTo.isEmpty ? .to : .body
        }
        // Saving a draft starts with the user's first edit, not with the
        // text a reply or forward fills in.
        .onChange(of: state.composeTo) {
            state.composeEdited()
            if focusedField == .to { state.suggestRecipients(.to) }
        }
        .onChange(of: state.composeCc) {
            state.composeEdited()
            if focusedField == .cc { state.suggestRecipients(.cc) }
        }
        .onChange(of: state.composeBcc) {
            state.composeEdited()
            if focusedField == .bcc { state.suggestRecipients(.bcc) }
        }
        // Contacts show under the field being typed in (#179).
        .onChange(of: focusedField) { state.hideSuggestions() }
        .onChange(of: state.composeSubject) { state.composeEdited() }
        .onChange(of: state.composeBody) { state.composeEdited() }
        #if os(iOS)
        .fileImporter(
            isPresented: $showFilePicker,
            allowedContentTypes: [.data],
            allowsMultipleSelection: true
        ) { result in
            if case .success(let urls) = result {
                for url in urls {
                    guard url.startAccessingSecurityScopedResource() else { continue }
                    state.addComposeAttachment(url: url)
                    url.stopAccessingSecurityScopedResource()
                }
            }
        }
        .onChange(of: photoPickerItems) { _, items in
            Task {
                for item in items {
                    await state.addComposeAttachment(photoItem: item)
                }
                photoPickerItems = []
            }
        }
        #endif
    }

    private func pickFiles() {
        #if os(macOS)
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = true
        panel.canChooseDirectories = false
        guard panel.runModal() == .OK else { return }
        for url in panel.urls {
            state.addComposeAttachment(url: url)
        }
        #else
        showFilePicker = true
        #endif
    }
}

struct ComposeAttachmentsBar: View {
    let state: MailState

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(state.composeAttachments) { att in
                    HStack(spacing: 4) {
                        Image(systemName: "doc")
                            .foregroundStyle(.secondary)
                        Text(att.filename)
                            .lineLimit(1)
                            .font(.caption)
                        Text(humanSize(att.data.count))
                            .font(.caption2)
                            .foregroundStyle(.tertiary)
                        Button {
                            state.removeComposeAttachment(att)
                        } label: {
                            Image(systemName: "xmark.circle.fill")
                                .foregroundStyle(.secondary)
                        }
                        .buttonStyle(.plain)
                    }
                    .padding(.horizontal, 8)
                    .padding(.vertical, 4)
                    .background(.quaternary.opacity(0.5))
                    .clipShape(Capsule())
                }
            }
            .padding(.horizontal)
            .padding(.vertical, 6)
        }
    }

    private func humanSize(_ bytes: Int) -> String {
        let formatter = ByteCountFormatter()
        formatter.countStyle = .file
        return formatter.string(fromByteCount: Int64(bytes))
    }
}
