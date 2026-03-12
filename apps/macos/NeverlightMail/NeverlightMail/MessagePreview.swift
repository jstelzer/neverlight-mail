import SwiftUI

struct MessagePreview: View {
    let state: MailState

    var body: some View {
        if let message = state.selectedMessage {
            VStack(spacing: 0) {
                #if os(macOS)
                HStack(spacing: 12) {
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
                .buttonStyle(.borderless)
                .padding(.horizontal)
                .padding(.vertical, 8)

                Divider()
                #endif

            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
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
            } // VStack
            #if os(iOS)
            .toolbar {
                ToolbarItemGroup(placement: .bottomBar) {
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

                    Spacer()

                    Button(role: .destructive) {
                        state.requestDeleteMessage(message)
                    } label: {
                        Label("Delete", systemImage: "trash")
                    }
                }
            }
            #endif
        } else {
            ContentUnavailableView("Select a message to read", systemImage: "envelope.open", description: Text("Choose a message from the list"))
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
