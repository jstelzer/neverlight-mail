import Foundation
#if os(iOS)
import PhotosUI
import SwiftUI
#endif

extension MailState {
    /// The account compose sends from: the selected folder's, else the first.
    private var composeAccount: AccountInfo? {
        if let accountId = selectedFolder?.accountId,
           let account = accounts.first(where: { $0.id == accountId }) {
            return account
        }
        return accounts.first
    }

    var senderAddress: String {
        composeAccount?.email ?? ""
    }

    /// From addresses to offer. Any other address can be typed; the server
    /// must have an identity that allows it (e.g. `*@domain`).
    var senderChoices: [String] {
        composeAccount?.senderAddresses ?? []
    }

    func resetCompose() {
        composeFrom = senderAddress
        composeTo = ""
        composeSubject = ""
        composeBody = ""
        composeInReplyTo = nil
        composeReferences = nil
        composeAttachments = []
    }

    func newCompose() {
        resetCompose()
        isComposing = true
    }

    func reply(to message: MessageInfo) {
        resetCompose()
        composeTo = message.from
        // Reply from the address the original was sent to, if it is one of
        // yours (including a catch-all); resetCompose set the default.
        let accountId = message.accountId
        let recipients = message.to
        Task {
            guard let sender = await store.replySender(accountId: accountId, recipients: recipients),
                  isComposing else { return }
            composeFrom = sender
        }
        composeSubject = message.subject.hasPrefix("Re: ") ? message.subject : "Re: \(message.subject)"
        if let mid = message.messageId {
            composeInReplyTo = mid
            if let existing = message.inReplyTo {
                composeReferences = "\(existing) \(mid)"
            } else {
                composeReferences = mid
            }
        }
        let bodyText = bodyTextForMessage(message)
        let quoted = bodyText
            .components(separatedBy: "\n")
            .map { "> \($0)" }
            .joined(separator: "\n")
        composeBody = "\n\nOn \(message.fullDate), \(message.from) wrote:\n\(quoted)"
        isComposing = true
    }

    func forward(_ message: MessageInfo) {
        resetCompose()
        composeSubject = message.subject.hasPrefix("Fwd: ") ? message.subject : "Fwd: \(message.subject)"
        let bodyText = bodyTextForMessage(message)
        composeBody = "\n\n---------- Forwarded message ----------\nFrom: \(message.from)\nDate: \(message.fullDate)\nSubject: \(message.subject)\nTo: \(message.to)\n\n\(bodyText)"
        isComposing = true
    }

    private func bodyTextForMessage(_ message: MessageInfo) -> String {
        conversation.first(where: { $0.id == message.emailId })?.body?.plain ?? ""
    }

    func addComposeAttachment(url: URL) {
        guard let data = try? Data(contentsOf: url) else { return }
        let mimeType = mimeTypeForURL(url)
        composeAttachments.append(ComposeAttachment(
            id: UUID().uuidString,
            filename: url.lastPathComponent,
            mimeType: mimeType,
            data: data
        ))
    }

    func removeComposeAttachment(_ attachment: ComposeAttachment) {
        composeAttachments.removeAll { $0.id == attachment.id }
    }

    #if os(iOS)
    func addComposeAttachment(photoItem: PhotosPickerItem) async {
        guard let data = try? await photoItem.loadTransferable(type: Data.self) else { return }
        let contentType = photoItem.supportedContentTypes.first
        let mimeType: String
        let ext: String
        if let uti = contentType?.identifier {
            switch uti {
            case "public.png":
                mimeType = "image/png"; ext = "png"
            case "public.gif":
                mimeType = "image/gif"; ext = "gif"
            case "public.heic":
                mimeType = "image/heic"; ext = "heic"
            case "public.mpeg-4":
                mimeType = "video/mp4"; ext = "mp4"
            case "com.apple.quicktime-movie":
                mimeType = "video/quicktime"; ext = "mov"
            default:
                mimeType = "image/jpeg"; ext = "jpg"
            }
        } else {
            mimeType = "image/jpeg"; ext = "jpg"
        }
        let filename = "photo-\(UUID().uuidString.prefix(8)).\(ext)"
        composeAttachments.append(ComposeAttachment(
            id: UUID().uuidString,
            filename: filename,
            mimeType: mimeType,
            data: data
        ))
    }
    #endif

    func sendCompose() async {
        guard !accounts.isEmpty else {
            status = "Not connected"
            return
        }

        let opId = beginOperation(
            "jmap-send",
            [
                "accountId": selectedFolder?.accountId ?? "-",
                "attachments": String(composeAttachments.count)
            ]
        )
        isSending = true
        defer { isSending = false }
        diagnosticsSendAttempts += 1
        let sendStartedAt = Date()

        do {
            if composeAttachments.isEmpty {
                try await store.sendMessage(
                    accountHint: selectedFolder?.accountId,
                    from: composeFrom,
                    to: composeTo,
                    subject: composeSubject,
                    body: composeBody,
                    inReplyTo: composeInReplyTo,
                    references: composeReferences
                )
            } else {
                try await store.sendMessageWithAttachments(
                    accountHint: selectedFolder?.accountId,
                    from: composeFrom,
                    to: composeTo,
                    subject: composeSubject,
                    body: composeBody,
                    inReplyTo: composeInReplyTo,
                    references: composeReferences,
                    attachments: composeAttachments
                )
            }
            diagnosticsSendSuccessCount += 1
            diagnosticsLastSendSuccessAt = Date()
            diagnosticsLastSendDurationMs = Int(Date().timeIntervalSince(sendStartedAt) * 1000)
            diagnosticsLastSendError = "-"
            trace(opId, "succeeded", ["durationMs": String(diagnosticsLastSendDurationMs)])
            isComposing = false
            setTransientStatus("Message sent")
        } catch {
            diagnosticsSendFailureCount += 1
            diagnosticsLastSendFailureAt = Date()
            diagnosticsLastSendDurationMs = Int(Date().timeIntervalSince(sendStartedAt) * 1000)
            let message = errorMessage(error)
            diagnosticsLastSendError = message
            trace(opId, "failed", [
                "durationMs": String(diagnosticsLastSendDurationMs),
                "error": message
            ])
            status = "Send failed: \(message)"
        }
    }

    func mimeTypeForURL(_ url: URL) -> String {
        let ext = url.pathExtension.lowercased()
        switch ext {
        case "pdf": return "application/pdf"
        case "png": return "image/png"
        case "jpg", "jpeg": return "image/jpeg"
        case "gif": return "image/gif"
        case "zip": return "application/zip"
        case "txt": return "text/plain"
        case "html", "htm": return "text/html"
        case "csv": return "text/csv"
        case "doc": return "application/msword"
        case "docx": return "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
        default: return "application/octet-stream"
        }
    }
}
