import Foundation

/// The auto-reply (#178, core `vacation`). Each account's is read after
/// connecting and on every refresh; where the server offers one, the
/// account's sidebar header has a reply button that opens a sheet on it,
/// and while it's on, a row under the header says what it does.
extension MailState {
    func checkAllAutoReplies() {
        for account in accounts {
            Task { await checkAutoReply(account.id) }
        }
    }

    func checkAutoReply(_ accountId: String) async {
        do {
            let read = try await store.autoReply(accountId: accountId)
            guard !removedAccounts.contains(accountId) else { return }
            autoReplyByAccount[accountId] = read
        } catch MailStoreError.noSession {
            // Connecting reads it.
        } catch {
            // Only the sidebar's row is missing; the next refresh reads it again.
            Self.logger.warning(
                "Reading the auto-reply for \(accountId, privacy: .public) failed: \(errorMessage(error))")
        }
    }

    /// Read the account's auto-reply afresh, then open the sheet on it.
    func requestOpenAutoReply(_ accountId: String) {
        Task { await openAutoReply(accountId) }
    }

    func openAutoReply(_ accountId: String) async {
        let label = accounts.first { $0.id == accountId }?.label ?? accountId
        do {
            let read = try await store.autoReply(accountId: accountId)
            guard !removedAccounts.contains(accountId) else { return }
            autoReplyByAccount[accountId] = read
            guard case .known(let form, _) = read else {
                status = "\(label) has no auto-reply here (its server, or its sign-in, doesn't offer one)"
                return
            }
            autoReplySheet = AutoReplySheet(accountId: accountId, label: label, form: form)
        } catch {
            status = "Couldn't read the auto-reply: \(errorMessage(error))"
            await handleFailure(error, accountId: accountId, doing: .Action, reason: "auto-reply")
        }
    }

    func requestSaveAutoReply(_ form: AutoReplyForm) {
        Task { await saveAutoReply(form) }
    }

    func saveAutoReply(_ form: AutoReplyForm) async {
        guard var sheet = autoReplySheet, sheet.phase == .editing else { return }
        sheet.form = form
        sheet.phase = .saving
        sheet.error = nil
        autoReplySheet = sheet
        do {
            let saved = try await store.saveAutoReply(accountId: sheet.accountId, form: sheet.form)
            guard !removedAccounts.contains(sheet.accountId) else { return }
            autoReplyByAccount[sheet.accountId] = saved
            autoReplySheet = nil
            setTransientStatus(saved.summary.map { "Auto-reply saved: \($0)" } ?? "Auto-reply off")
        } catch {
            sheet.phase = .editing
            sheet.error = errorMessage(error)
            autoReplySheet = sheet
            await handleFailure(error, accountId: sheet.accountId, doing: .Action, reason: "auto-reply")
        }
    }
}

/// The open auto-reply sheet.
struct AutoReplySheet: Identifiable, Equatable {
    let accountId: String
    let label: String
    var form: AutoReplyForm
    var phase: Phase = .editing
    /// Why the last save didn't happen.
    var error: String?

    var id: String { accountId }

    enum Phase: Equatable {
        case editing
        case saving
    }
}
