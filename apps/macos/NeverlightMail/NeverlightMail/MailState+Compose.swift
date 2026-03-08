import Foundation

extension MailState {
    var senderAddress: String {
        if let accountId = selectedFolder?.accountId,
           let account = accounts.first(where: { $0.id == accountId }) {
            return account.email
        }
        return accounts.first?.email ?? ""
    }

    func resetCompose() {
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
        composeSubject = message.subject.hasPrefix("Re: ") ? message.subject : "Re: \(message.subject)"
        composeBody = "\n\nOn \(message.date), \(message.from) wrote:\n> "
        isComposing = true
    }

    func forward(_ message: MessageInfo) {
        resetCompose()
        composeSubject = message.subject.hasPrefix("Fwd: ") ? message.subject : "Fwd: \(message.subject)"
        let bodyText = messageBody?.plain ?? ""
        composeBody = "\n\n---------- Forwarded message ----------\nFrom: \(message.from)\nDate: \(message.date)\nSubject: \(message.subject)\nTo: \(message.to)\n\n\(bodyText)"
        isComposing = true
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
        diagnosticsSmtpSendAttempts += 1
        let sendStartedAt = Date()

        do {
            if composeAttachments.isEmpty {
                try await store.sendMessage(
                    accountHint: selectedFolder?.accountId,
                    to: composeTo,
                    subject: composeSubject,
                    body: composeBody,
                    inReplyTo: composeInReplyTo,
                    references: composeReferences
                )
            } else {
                try await store.sendMessageWithAttachments(
                    accountHint: selectedFolder?.accountId,
                    to: composeTo,
                    subject: composeSubject,
                    body: composeBody,
                    inReplyTo: composeInReplyTo,
                    references: composeReferences,
                    attachments: composeAttachments
                )
            }
            diagnosticsSmtpSendSuccessCount += 1
            diagnosticsLastSmtpSuccessAt = Date()
            diagnosticsLastSmtpSendDurationMs = Int(Date().timeIntervalSince(sendStartedAt) * 1000)
            diagnosticsLastSmtpError = "-"
            trace(opId, "succeeded", ["durationMs": String(diagnosticsLastSmtpSendDurationMs)])
            isComposing = false
            setTransientStatus("Message sent")
        } catch {
            diagnosticsSmtpSendFailureCount += 1
            diagnosticsLastSmtpFailureAt = Date()
            diagnosticsLastSmtpSendDurationMs = Int(Date().timeIntervalSince(sendStartedAt) * 1000)
            let message = errorMessage(error)
            diagnosticsLastSmtpError = message
            trace(opId, "failed", [
                "durationMs": String(diagnosticsLastSmtpSendDurationMs),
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
