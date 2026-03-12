import SwiftUI

struct MessagePreview: View {
    let state: MailState

    /// The message targeted by toolbar actions (active conversation entry or selected message)
    private var activeMessage: MessageInfo? {
        if !state.conversation.isEmpty,
           let activeId = state.activeConversationId,
           let entry = state.conversation.first(where: { $0.id == activeId }) {
            return entry.message
        }
        return state.selectedMessage
    }

    var body: some View {
        if !state.conversation.isEmpty {
            conversationView
        } else if let message = state.selectedMessage {
            singleMessageView(message)
        } else {
            ContentUnavailableView("Select a message to read", systemImage: "envelope.open", description: Text("Choose a message from the list"))
        }
    }

    // MARK: - Conversation View

    private var conversationView: some View {
        VStack(spacing: 0) {
            if let message = activeMessage {
                messageToolbar(message)
                Divider()
            }

            ScrollView {
                LazyVStack(alignment: .leading, spacing: 8) {
                    ForEach(state.conversation) { entry in
                        conversationCard(entry)
                            .onTapGesture {
                                state.activeConversationId = entry.id
                            }
                    }
                }
                .padding()
            }
        }
        #if os(iOS)
        .toolbar {
            if let message = activeMessage {
                ToolbarItemGroup(placement: .bottomBar) {
                    messageToolbarButtons(message)
                }
            }
        }
        #endif
    }

    private func conversationCard(_ entry: ConversationEntry) -> some View {
        let isActive = state.activeConversationId == entry.id

        return VStack(alignment: .leading, spacing: 8) {
            messageHeader(entry.message)

            if entry.loaded {
                if let body = entry.body {
                    if !body.markdown.isEmpty {
                        Text(LocalizedStringKey(body.markdown))
                            .font(.body)
                            .textSelection(.enabled)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    } else {
                        Text(body.plain)
                            .font(.body)
                            .textSelection(.enabled)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }

                    if !body.attachments.isEmpty {
                        AttachmentsSection(attachments: body.attachments, state: state)
                    }
                } else {
                    Text("Failed to load message body")
                        .font(.body)
                        .foregroundStyle(.secondary)
                        .italic()
                }
            } else {
                ProgressView("Loading...")
                    .font(.caption)
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(entry.isSent ? Color.accentColor.opacity(0.08) : Color.secondary.opacity(0.08))
        .overlay(
            RoundedRectangle(cornerRadius: 8)
                .stroke(isActive ? Color.accentColor : Color.clear, lineWidth: 2)
        )
        .clipShape(RoundedRectangle(cornerRadius: 8))
    }

    // MARK: - Single Message View

    private func singleMessageView(_ message: MessageInfo) -> some View {
        VStack(spacing: 0) {
            #if os(macOS)
            messageToolbar(message)
            Divider()
            #endif

            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    messageHeader(message)

                    if let body = state.messageBody {
                        Divider()

                        if !body.markdown.isEmpty {
                            Text(LocalizedStringKey(body.markdown))
                                .font(.body)
                                .textSelection(.enabled)
                                .frame(maxWidth: .infinity, alignment: .leading)
                        } else {
                            Text(body.plain)
                                .font(.body)
                                .textSelection(.enabled)
                                .frame(maxWidth: .infinity, alignment: .leading)
                        }

                        if !body.attachments.isEmpty {
                            AttachmentsSection(attachments: body.attachments, state: state)
                        }
                    } else if state.isLoadingBody {
                        Divider()
                        ProgressView("Loading message...")
                            .frame(maxWidth: .infinity)
                            .padding(.top, 20)
                    }
                }
                .padding()
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        #if os(iOS)
        .toolbar {
            ToolbarItemGroup(placement: .bottomBar) {
                messageToolbarButtons(message)
            }
        }
        #endif
    }

    // MARK: - Shared Components

    private func messageHeader(_ message: MessageInfo) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(message.subject.isEmpty ? "(No Subject)" : message.subject)
                .font(.title2)
                .fontWeight(.semibold)
                .textSelection(.enabled)

            Grid(alignment: .leading, horizontalSpacing: 12, verticalSpacing: 6) {
                GridRow {
                    Text("From")
                        .foregroundStyle(.secondary)
                        .fontWeight(.medium)
                    Text(message.from)
                        .textSelection(.enabled)
                }
                GridRow {
                    Text("To")
                        .foregroundStyle(.secondary)
                        .fontWeight(.medium)
                    Text(message.to)
                        .textSelection(.enabled)
                }
                GridRow {
                    Text("Date")
                        .foregroundStyle(.secondary)
                        .fontWeight(.medium)
                    Text(message.date)
                        .textSelection(.enabled)
                }
            }
            .font(.body)
        }
    }

    private func messageToolbar(_ message: MessageInfo) -> some View {
        #if os(macOS)
        HStack(spacing: 12) {
            messageToolbarButtons(message)
        }
        .buttonStyle(.borderless)
        .padding(.horizontal)
        .padding(.vertical, 8)
        #else
        EmptyView()
        #endif
    }

    @ViewBuilder
    private func messageToolbarButtons(_ message: MessageInfo) -> some View {
        Button {
            state.reply(to: message)
        } label: {
            Label("Reply", systemImage: "arrowshape.turn.up.left")
        }

        Button {
            state.forward(message)
        } label: {
            Label("Forward", systemImage: "arrowshape.turn.up.right")
        }

        Spacer()

        Button {
            state.requestToggleRead(message)
        } label: {
            Label(
                message.isRead ? "Unread" : "Read",
                systemImage: message.isRead ? "envelope.badge" : "envelope.open"
            )
        }

        Button {
            state.requestToggleStar(message)
        } label: {
            Label(
                message.isStarred ? "Unstar" : "Star",
                systemImage: message.isStarred ? "star.slash" : "star.fill"
            )
        }

        Button(role: .destructive) {
            state.requestDeleteMessage(message)
        } label: {
            Label("Delete", systemImage: "trash")
        }
    }
}

struct AttachmentsSection: View {
    let attachments: [AttachmentInfo]
    let state: MailState

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Divider()

            Label("Attachments (\(attachments.count))", systemImage: "paperclip")
                .font(.headline)

            ForEach(attachments) { attachment in
                AttachmentCard(attachment: attachment, state: state)
            }
        }
    }
}

struct AttachmentCard: View {
    let attachment: AttachmentInfo
    let state: MailState

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let image = attachment.image {
                #if os(macOS)
                Image(nsImage: image)
                    .resizable()
                    .aspectRatio(contentMode: .fit)
                    .frame(maxWidth: 500, maxHeight: 400)
                    .clipShape(RoundedRectangle(cornerRadius: 6))
                #else
                Image(uiImage: image)
                    .resizable()
                    .aspectRatio(contentMode: .fit)
                    .frame(maxWidth: 500, maxHeight: 400)
                    .clipShape(RoundedRectangle(cornerRadius: 6))
                #endif
            }

            HStack {
                Image(systemName: iconForMimeType(attachment.mimeType))
                    .foregroundStyle(.secondary)

                VStack(alignment: .leading) {
                    Text(attachment.filename)
                        .fontWeight(.medium)
                    Text("\(attachment.mimeType) — \(attachment.humanSize)")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }

                Spacer()

                Button("Save…") {
                    state.saveAttachment(attachment)
                }
            }
        }
        .padding(10)
        .background(.quaternary.opacity(0.5))
        .clipShape(RoundedRectangle(cornerRadius: 8))
    }

    private func iconForMimeType(_ mimeType: String) -> String {
        let lower = mimeType.lowercased()
        if lower.hasPrefix("image/") { return "photo" }
        if lower.contains("pdf") { return "doc.richtext" }
        if lower.contains("zip") || lower.contains("tar") || lower.contains("gzip") { return "doc.zipper" }
        if lower.contains("text/") { return "doc.text" }
        if lower.contains("audio/") { return "waveform" }
        if lower.contains("video/") { return "film" }
        return "doc"
    }
}
