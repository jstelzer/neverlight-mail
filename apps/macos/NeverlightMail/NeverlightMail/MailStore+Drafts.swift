import Foundation

/// Compose's fields, as a draft saves them (#10).
struct DraftFields: Sendable {
    let draftId: String
    let from: String
    let to: String
    let cc: String
    let bcc: String
    let subject: String
    let body: String
    let inReplyTo: String?
    let references: String?
    let respondsTo: RespondsTo?
}

/// The message a draft replies to or forwards, by email ID: sending the
/// draft marks it answered or forwarded (#102).
enum RespondsTo: Sendable, Equatable {
    case reply(emailId: String)
    case forward(emailId: String)

    init?(_ ffi: FfiRespondsTo) {
        switch ffi {
        case .Nothing: return nil
        case .Reply(let emailId): self = .reply(emailId: emailId.toString())
        case .Forward(let emailId): self = .forward(emailId: emailId.toString())
        }
    }

    static func ffi(_ respondsTo: RespondsTo?) -> FfiRespondsTo {
        switch respondsTo {
        case nil: return .Nothing
        case .reply(let emailId): return .Reply(email_id: RustString(emailId))
        case .forward(let emailId): return .Forward(email_id: RustString(emailId))
        }
    }
}

/// A Drafts-folder message opened for editing.
struct ResumedDraft: Sendable {
    let fields: DraftFields
    let attachments: [ComposeAttachment]
}

extension MailStore {
    private func draftSession(_ accountId: String) throws -> FfiJmapSession {
        guard let session = sessions[accountId] else { throw MailStoreError.noSession }
        return session
    }

    /// Save on the device: no network.
    func saveDraft(accountId: String, _ fields: DraftFields) async throws {
        let draft = FfiDraft(
            draft_id: RustString(fields.draftId),
            from: RustString(fields.from),
            to: RustString(fields.to),
            cc: RustString(fields.cc),
            bcc: RustString(fields.bcc),
            subject: RustString(fields.subject),
            body: RustString(fields.body),
            in_reply_to: fields.inReplyTo.map { RustString($0) },
            references: fields.references.map { RustString($0) },
            responds_to: RespondsTo.ffi(fields.respondsTo)
        )
        try await draftSession(accountId).save_draft(draft)
    }

    /// Why a file of `size` bytes named `filename` can't join attachments
    /// totalling `attachedBytes`, or nil if it fits (#99). The account's
    /// session knows the server's limits; without one, only what a draft
    /// keeps on the device applies.
    func attachmentRefusal(accountId: String?, attachedBytes: Int, filename: String, size: Int) -> String? {
        let attached = UInt64(attachedBytes)
        let bytes = UInt64(size)
        guard let accountId, let session = sessions[accountId] else {
            return ffi_attachment_refusal_local(attached, filename, bytes)?.toString()
        }
        return session.attachment_refusal(attached, filename, bytes)?.toString()
    }

    /// Replace a saved draft's attachments.
    func setDraftAttachments(accountId: String, draftId: String, _ attachments: [ComposeAttachment]) async throws {
        let items = ffi_new_attachments()
        for att in attachments {
            let bytes = RustVec<UInt8>()
            for byte in att.data {
                bytes.push(value: byte)
            }
            items.add(att.filename, att.mimeType, bytes)
        }
        try await draftSession(accountId).set_draft_attachments(draftId, items)
    }

    /// Copy a saved draft to the Drafts mailbox (no-op when it's current).
    /// Returns what to tell the user about the copy it replaced (#296):
    /// sent already, or edited on another device.
    func pushDraft(accountId: String, draftId: String) async throws -> String? {
        let notice = try await draftSession(accountId).push_draft(draftId).toString()
        return notice.isEmpty ? nil : notice
    }

    /// Delete a draft here and on the server. Returns why its server copy
    /// stayed in Drafts, if it did (offline).
    func discardDraft(accountId: String, draftId: String) async throws -> String? {
        switch try await draftSession(accountId).discard_draft(draftId) {
        case .Everywhere:
            return nil
        case .ServerCopyLeft(let message):
            return message.toString()
        }
    }

    func resumeDraft(accountId: String, emailId: String) async throws -> ResumedDraft {
        Self.resumed(try await draftSession(accountId).resume_draft(emailId))
    }

    /// This device's copy of a draft, by draft ID: one taken out of the
    /// outbox to edit (#11).
    func loadDraft(accountId: String, draftId: String) async throws -> ResumedDraft {
        Self.resumed(try await draftSession(accountId).load_draft(draftId))
    }

    private static func resumed(_ resumed: FfiResumedDraft) -> ResumedDraft {
        let draft = resumed.draft()
        var attachments: [ComposeAttachment] = []
        for index in 0..<resumed.attachment_count() {
            guard let info = resumed.attachment_info_at(index) else { continue }
            let bytes = resumed.attachment_bytes_at(index)
            attachments.append(
                ComposeAttachment(
                    id: UUID().uuidString,
                    filename: info.filename.toString(),
                    mimeType: info.mime_type.toString(),
                    data: Data(bytes: bytes.as_ptr(), count: bytes.count)
                ))
        }
        let fields = DraftFields(
            draftId: draft.draft_id.toString(),
            from: draft.from.toString(),
            to: draft.to.toString(),
            cc: draft.cc.toString(),
            bcc: draft.bcc.toString(),
            subject: draft.subject.toString(),
            body: draft.body.toString(),
            inReplyTo: draft.in_reply_to?.toString(),
            references: draft.references?.toString(),
            respondsTo: RespondsTo(draft.responds_to)
        )
        return ResumedDraft(fields: fields, attachments: attachments)
    }
}
