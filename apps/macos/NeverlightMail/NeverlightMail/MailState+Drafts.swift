import Foundation

/// Drafts (#10): compose saves on the device a moment after each edit and
/// pushes to the Drafts mailbox now and then; Close keeps the draft, Discard
/// deletes it, and a Drafts-folder message opens for editing.
extension MailState {
    /// The most often compose pushes to the server while typing.
    private static let draftPushInterval: TimeInterval = 30

    enum DraftPush {
        /// Only when the last push is older than `draftPushInterval`.
        case whenDue
        case now
    }

    /// Whether the open folder is an account's Drafts mailbox.
    var isViewingDrafts: Bool {
        selectedFolder?.role == "drafts"
    }

    /// The user changed compose. Prefilled text (reply, forward) isn't an
    /// edit: a draft starts with the first one.
    func composeEdited() {
        guard isComposing else { return }
        if composeDraftId == nil {
            composeDraftId = UUID().uuidString
        }
        draftSaveTask?.cancel()
        draftSaveTask = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(1500))
            guard !Task.isCancelled, let self, let snapshot = self.draftSnapshot() else { return }
            self.draftSaveTask = nil
            await self.saveDraft(snapshot, push: .whenDue)
        }
    }

    /// Attachments changed: save them with the draft right away.
    func composeAttachmentsChanged() {
        if composeDraftId == nil {
            composeDraftId = UUID().uuidString
        }
        guard let snapshot = draftSnapshot() else { return }
        Task {
            do {
                try await store.saveDraft(accountId: snapshot.accountId, snapshot.fields)
                // Read now, not when scheduled: the last write is the latest list.
                try await store.setDraftAttachments(
                    accountId: snapshot.accountId,
                    draftId: snapshot.fields.draftId,
                    composeAttachments
                )
            } catch {
                status = "Couldn't save the draft: \(errorMessage(error))"
            }
        }
    }

    /// Compose closed however it was (Close, Escape, a swipe on iOS): keep
    /// the draft, saved here and pushed to Drafts. Send and Discard clear
    /// the draft first, so there's nothing to keep.
    func composeDismissed() {
        // After the draft is taken: a waiting mail link opens next (#330).
        defer { deliverPendingMailto() }
        let pendingEdit = draftSaveTask
        pendingEdit?.cancel()
        draftSaveTask = nil
        guard let snapshot = draftSnapshot() else { return }
        composeDraftId = nil
        Task {
            switch pendingEdit {
            case .some:
                await saveDraft(snapshot, push: .now)
            case .none:
                // Nothing unsaved; push in case the last save wasn't (a no-op
                // when the server copy is current).
                await pushDraft(accountId: snapshot.accountId, draftId: snapshot.fields.draftId)
            }
            setTransientStatus("Draft saved")
        }
    }

    /// Close compose and delete the draft here and on the server.
    func discardCompose() {
        draftSaveTask?.cancel()
        draftSaveTask = nil
        let draft = (composeAccountId, composeDraftId)
        composeDraftId = nil
        isComposing = false
        guard case (let accountId?, let draftId?) = draft else { return }
        Task {
            do {
                if let why = try await store.discardDraft(accountId: accountId, draftId: draftId) {
                    status = "Draft discarded here; still in Drafts on the server: \(why)"
                } else {
                    setTransientStatus("Draft discarded")
                }
            } catch {
                status = "Couldn't discard the draft: \(errorMessage(error))"
            }
        }
    }

    /// Open a Drafts-folder message in compose: this device's copy if it
    /// has one, else the server's.
    func requestEditDraft(_ message: MessageInfo) {
        Task { await editDraft(message) }
    }

    private func editDraft(_ message: MessageInfo) async {
        do {
            let resumed = try await store.resumeDraft(accountId: message.accountId, emailId: message.emailId)
            openResumed(resumed, accountId: message.accountId)
        } catch {
            status = "Couldn't open the draft: \(errorMessage(error))"
        }
    }

    /// Open this device's copy of a draft in compose: one taken out of the
    /// outbox to edit (#11).
    func resumeLocalDraft(accountId: String, draftId: String) async {
        do {
            openResumed(try await store.loadDraft(accountId: accountId, draftId: draftId), accountId: accountId)
        } catch {
            status = "Couldn't open the draft: \(errorMessage(error))"
        }
    }

    private func openResumed(_ resumed: ResumedDraft, accountId: String) {
        resetCompose()
        let fields = resumed.fields
        composeAccountId = accountId
        composeDraftId = fields.draftId
        composeFrom = fields.from
        composeTo = fields.to
        composeCc = fields.cc
        composeBcc = fields.bcc
        composeSubject = fields.subject
        composeBody = fields.body
        composeInReplyTo = fields.inReplyTo
        composeReferences = fields.references
        composeRespondsTo = fields.respondsTo
        composeAttachments = resumed.attachments
        lastDraftPush = Date()
        isComposing = true
    }

    /// Compose as a draft, with the account it belongs to. `nil` before the
    /// first edit, or without an account.
    func draftSnapshot() -> (accountId: String, fields: DraftFields)? {
        guard let accountId = composeAccountId, let draftId = composeDraftId else { return nil }
        let fields = DraftFields(
            draftId: draftId,
            from: composeFrom.isEmpty ? senderAddress : composeFrom,
            to: composeTo,
            cc: composeCc,
            bcc: composeBcc,
            subject: composeSubject,
            body: composeBody,
            inReplyTo: composeInReplyTo,
            references: composeReferences,
            respondsTo: composeRespondsTo
        )
        return (accountId, fields)
    }

    /// Save on the device, then push when asked. A failed push isn't shown:
    /// the draft is safe here and goes up with the next push, or when the
    /// account next connects.
    private func saveDraft(_ snapshot: (accountId: String, fields: DraftFields), push: DraftPush) async {
        do {
            try await store.saveDraft(accountId: snapshot.accountId, snapshot.fields)
        } catch {
            status = "Couldn't save the draft: \(errorMessage(error))"
            return
        }
        if case .whenDue = push,
            Date().timeIntervalSince(lastDraftPush ?? .distantPast) < Self.draftPushInterval
        {
            return
        }
        await pushDraft(accountId: snapshot.accountId, draftId: snapshot.fields.draftId)
    }

    private func pushDraft(accountId: String, draftId: String) async {
        lastDraftPush = Date()
        let opId = beginOperation("draft-push", ["accountId": accountId])
        do {
            if let notice = try await store.pushDraft(accountId: accountId, draftId: draftId) {
                status = notice
            }
            trace(opId, "succeeded")
        } catch {
            trace(opId, "failed", ["error": errorMessage(error)])
        }
    }
}
