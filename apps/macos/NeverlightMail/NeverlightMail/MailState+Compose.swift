import Foundation

#if os(iOS)
import PhotosUI
import SwiftUI
#endif

extension MailState {
    /// The account compose sends from: the selected folder's, else the first.
    private var composeAccount: AccountInfo? {
        if let accountId = selectedFolder?.accountId,
            let account = accounts.first(where: { $0.id == accountId })
        {
            return account
        }
        return accounts.first
    }

    /// A new message's From: the address last sent from, else the first of
    /// Send as, else the session's sender (#152; core `ordered_senders`).
    var senderAddress: String {
        composeAccount?.senderAddresses.first ?? composeAccount?.email ?? ""
    }

    /// From addresses to offer. Any other address can be typed; the server
    /// must have an identity that allows it (e.g. `*@domain`).
    var senderChoices: [String] {
        composeAccount?.senderAddresses ?? []
    }

    func resetCompose() {
        draftSaveTask?.cancel()
        draftSaveTask = nil
        composeAccountId = composeAccount?.id
        composeDraftId = nil
        lastDraftPush = nil
        composeFrom = senderAddress
        composeTo = ""
        composeCc = ""
        composeBcc = ""
        composeSubject = ""
        composeBody = ""
        composeInReplyTo = nil
        composeReferences = nil
        composeRespondsTo = nil
        composeAttachments = []
    }

    func newCompose() {
        resetCompose()
        isComposing = true
    }

    /// Reply, or reply all. Compose opens once the recipients are worked out,
    /// so filling them in isn't an edit that starts a draft.
    func reply(to message: MessageInfo, scope: ReplyScope = .sender) {
        Task {
            let recipients = await store.replyRecipients(message, scope: scope)
            // Reply from the address the original was sent to, if it is one
            // of yours (including a catch-all); resetCompose sets the default.
            let sender = await store.replySender(
                accountId: message.accountId,
                recipients: [message.to, message.cc].filter { !$0.isEmpty }.joined(separator: ", ")
            )
            guard !isComposing else { return }
            openReply(to: message, recipients: recipients ?? (message.from, ""), sender: sender)
        }
    }

    private func openReply(to message: MessageInfo, recipients: (to: String, cc: String), sender: String?) {
        resetCompose()
        composeAccountId = message.accountId
        composeTo = recipients.to
        composeCc = recipients.cc
        if let sender {
            composeFrom = sender
        }
        composeSubject = message.subject.hasPrefix("Re: ") ? message.subject : "Re: \(message.subject)"
        composeRespondsTo = .reply(emailId: message.emailId)
        if let mid = message.messageId {
            composeInReplyTo = mid
            if let existing = message.inReplyTo {
                composeReferences = "\(existing) \(mid)"
            } else {
                composeReferences = mid
            }
        }
        let bodyText = bodyTextForMessage(message)
        let quoted =
            bodyText
            .components(separatedBy: "\n")
            .map { "> \($0)" }
            .joined(separator: "\n")
        composeBody = "\n\nOn \(message.fullDate), \(message.from) wrote:\n\(quoted)"
        isComposing = true
    }

    func forward(_ message: MessageInfo) {
        resetCompose()
        composeAccountId = message.accountId
        composeSubject = message.subject.hasPrefix("Fwd: ") ? message.subject : "Fwd: \(message.subject)"
        composeRespondsTo = .forward(emailId: message.emailId)
        let bodyText = bodyTextForMessage(message)
        composeBody =
            "\n\n---------- Forwarded message ----------\nFrom: \(message.from)\nDate: \(message.fullDate)\nSubject: \(message.subject)\nTo: \(message.to)\n\n\(bodyText)"
        isComposing = true
    }

    private func bodyTextForMessage(_ message: MessageInfo) -> String {
        conversation.first(where: { $0.id == message.emailId })?.body?.plain ?? ""
    }

    func addComposeAttachment(url: URL) {
        guard let data = try? Data(contentsOf: url) else { return }
        let attachment = ComposeAttachment(
            id: UUID().uuidString,
            filename: url.lastPathComponent,
            mimeType: mimeTypeForURL(url),
            data: data
        )
        Task { await attachIfAllowed(attachment) }
    }

    /// Add `attachment` unless it's over the compose account's limits: the
    /// server's, and what a draft keeps on the device (#99). If the
    /// attachments change while core is asked, ask again with the new total.
    private func attachIfAllowed(_ attachment: ComposeAttachment) async {
        let accountId = composeAccountId ?? composeAccount?.id
        while true {
            let attached = composeAttachments.reduce(0) { $0 + $1.data.count }
            let refusal = await store.attachmentRefusal(
                accountId: accountId,
                attachedBytes: attached,
                filename: attachment.filename,
                size: attachment.data.count
            )
            guard attached == composeAttachments.reduce(0, { $0 + $1.data.count }) else { continue }
            if let refusal {
                status = "Not attached: \(refusal)"
                return
            }
            composeAttachments.append(attachment)
            composeAttachmentsChanged()
            return
        }
    }

    func removeComposeAttachment(_ attachment: ComposeAttachment) {
        composeAttachments.removeAll { $0.id == attachment.id }
        composeAttachmentsChanged()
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
                mimeType = "image/png"
                ext = "png"
            case "public.gif":
                mimeType = "image/gif"
                ext = "gif"
            case "public.heic":
                mimeType = "image/heic"
                ext = "heic"
            case "public.mpeg-4":
                mimeType = "video/mp4"
                ext = "mp4"
            case "com.apple.quicktime-movie":
                mimeType = "video/quicktime"
                ext = "mov"
            default:
                mimeType = "image/jpeg"
                ext = "jpg"
            }
        } else {
            mimeType = "image/jpeg"
            ext = "jpg"
        }
        let filename = "photo-\(UUID().uuidString.prefix(8)).\(ext)"
        await attachIfAllowed(
            ComposeAttachment(
                id: UUID().uuidString,
                filename: filename,
                mimeType: mimeType,
                data: data
            ))
    }
    #endif

    func requestSendCompose() {
        Task {
            await store.scheduleLatestLifecycleIntent(.sendCompose) {
                await self.sendCompose()
            }
        }
    }

    /// Send compose: save it as a draft (attachments too) and queue it in
    /// the outbox, which sends it now if it can, else on a later drain (#11).
    func sendCompose() async {
        if composeDraftId == nil {
            composeDraftId = UUID().uuidString
        }
        guard let snapshot = draftSnapshot() else {
            status = "Not connected"
            return
        }
        draftSaveTask?.cancel()
        draftSaveTask = nil

        let opId = beginOperation(
            "jmap-send",
            [
                "accountId": snapshot.accountId,
                "attachments": String(composeAttachments.count),
            ]
        )
        isSending = true
        defer { isSending = false }
        diagnosticsSendAttempts += 1
        let sendStartedAt = Date()

        do {
            let accountId = snapshot.accountId
            let draftId = snapshot.fields.draftId
            try await store.saveDraft(accountId: accountId, snapshot.fields)
            try await store.setDraftAttachments(accountId: accountId, draftId: draftId, composeAttachments)
            try await store.queueDraft(accountId: accountId, draftId: draftId)
            diagnosticsSendSuccessCount += 1
            diagnosticsLastSendSuccessAt = Date()
            diagnosticsLastSendDurationMs = Int(Date().timeIntervalSince(sendStartedAt) * 1000)
            diagnosticsLastSendError = "-"
            trace(opId, "queued", ["durationMs": String(diagnosticsLastSendDurationMs)])
            composeDraftId = nil  // queued: nothing to keep on close
            isComposing = false
            status = "Sending…"
            await drainOutbox(accountId)
        } catch {
            diagnosticsSendFailureCount += 1
            diagnosticsLastSendFailureAt = Date()
            diagnosticsLastSendDurationMs = Int(Date().timeIntervalSince(sendStartedAt) * 1000)
            let message = errorMessage(error)
            diagnosticsLastSendError = message
            trace(
                opId, "failed",
                [
                    "durationMs": String(diagnosticsLastSendDurationMs),
                    "error": message,
                ])
            status = "Not sent: \(message)"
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
