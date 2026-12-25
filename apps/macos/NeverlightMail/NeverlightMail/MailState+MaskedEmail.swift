import Foundation

#if os(macOS)
import AppKit
#else
import UIKit
#endif

/// Masked Email (#177, core `masked_email`). Each account's list is read
/// after connecting and on every refresh, the cache's first. Where it's
/// offered (or a new sign-in may get it), the account's sidebar header has
/// a button that opens a sheet on it; a message sent to one says which site
/// it was made for.
extension MailState {
    func checkAllMaskedEmails() {
        for account in accounts {
            Task { await checkMaskedEmail(account.id) }
        }
    }

    func checkMaskedEmail(_ accountId: String) async {
        do {
            let access = try await store.maskedAccess(accountId: accountId)
            guard !removedAccounts.contains(accountId) else { return }
            switch access {
            case .NotOffered:
                maskedByAccount[accountId] = .notOffered
                return
            case .SignInAgain:
                maskedByAccount[accountId] = .signInAgain
                return
            case .Offered:
                break
            }
            if maskedByAccount[accountId] == nil {
                await showCachedMaskedEmails(accountId)
            }
            guard !removedAccounts.contains(accountId) else { return }
            let read = maskedReadGuard(accountId).reading()
            applyMaskedRead(accountId, read: read, list: try await store.maskedEmails(accountId: accountId))
        } catch MailStoreError.noSession {
            // Connecting reads it.
        } catch {
            // The cached list, if any, stays; the next refresh reads it again.
            Self.logger.warning(
                "Reading masked addresses for \(accountId, privacy: .public) failed: \(errorMessage(error))")
        }
    }

    /// The server's list, read with ticket `read`: it replaces the account's
    /// unless a change was applied since it was sent (#256). The list as
    /// changed is newer; the next read brings the rest.
    func applyMaskedRead(_ accountId: String, read: UInt64, list: [MaskedAddress]) {
        guard !removedAccounts.contains(accountId) else { return }
        guard maskedReadGuard(accountId).current(read) else {
            Self.logger.debug("Dropping a masked list read from before a change")
            return
        }
        maskedByAccount[accountId] = .known(list)
    }

    /// A change applied to the account's list: a read sent before it is
    /// stale (#256).
    func maskedChanged(_ accountId: String, to list: [MaskedAddress]) {
        guard !removedAccounts.contains(accountId) else { return }
        maskedReadGuard(accountId).changed()
        maskedByAccount[accountId] = .known(list)
    }

    func maskedReadGuard(_ accountId: String) -> FfiReadGuard {
        if let guarded = maskedReads[accountId] { return guarded }
        let guarded = ffi_read_guard()
        maskedReads[accountId] = guarded
        return guarded
    }

    /// The cached list while the server's is read; the server's, if it came
    /// first, wins.
    private func showCachedMaskedEmails(_ accountId: String) async {
        do {
            let cached = try await store.cachedMaskedEmails(accountId: accountId)
            if !cached.isEmpty, !removedAccounts.contains(accountId), maskedByAccount[accountId] == nil {
                maskedByAccount[accountId] = .known(cached)
            }
        } catch {
            Self.logger.warning(
                "Reading cached masked addresses for \(accountId, privacy: .public) failed: \(errorMessage(error))")
        }
    }

    /// The masked address a message was sent to: its first recipient (To,
    /// then Cc; core parses them) that's one of its account's.
    func maskedAddress(for message: MessageInfo) -> MaskedAddress? {
        guard let list = maskedByAccount[message.accountId]?.list, !list.isEmpty else { return nil }
        for recipient in ffi_recipients(RustString(message.to), RustString(message.cc)) {
            let address = recipient.as_str().toString()
            if let found = list.first(where: { $0.email.caseInsensitiveCompare(address) == .orderedSame }) {
                return found
            }
        }
        return nil
    }

    func openMaskedEmails(_ accountId: String, highlight: String? = nil) {
        let label = accounts.first { $0.id == accountId }?.label ?? accountId
        maskedEmailSheet = MaskedEmailSheet(accountId: accountId, label: label, highlight: highlight)
    }

    func requestSetMaskedState(_ address: MaskedAddress, to state: MaskedAddressState) {
        Task { await setMaskedState(address, to: state) }
    }

    func setMaskedState(_ address: MaskedAddress, to state: MaskedAddressState) async {
        guard var sheet = maskedEmailSheet, sheet.work == .idle else { return }
        sheet.work = .changing(address.id)
        sheet.error = nil
        maskedEmailSheet = sheet
        defer { maskedEmailSheet?.work = .idle }
        do {
            try await store.setMaskedState(accountId: sheet.accountId, id: address.id, state: state)
            var list = maskedByAccount[sheet.accountId]?.list ?? []
            if let i = list.firstIndex(where: { $0.id == address.id }) {
                list[i].state = state
            }
            maskedChanged(sheet.accountId, to: list)
            setTransientStatus("\(address.email): \(state.label)")
        } catch {
            maskedEmailSheet?.error = "Couldn't change it: \(errorMessage(error))"
            await handleFailure(error, accountId: sheet.accountId, doing: .Action, reason: "masked email")
        }
    }

    func requestCreateMaskedEmail(site: String, note: String) {
        Task { await createMaskedEmail(site: site, note: note) }
    }

    /// A new address: listed, highlighted, and on the clipboard, ready to
    /// paste into the site's sign-up form. Returns whether it was made.
    @discardableResult
    func createMaskedEmail(site: String, note: String) async -> Bool {
        guard var sheet = maskedEmailSheet, sheet.work == .idle else { return false }
        sheet.work = .creating
        sheet.error = nil
        maskedEmailSheet = sheet
        defer { maskedEmailSheet?.work = .idle }
        do {
            let made = try await store.createMaskedEmail(accountId: sheet.accountId, site: site, note: note)
            maskedChanged(sheet.accountId, to: (maskedByAccount[sheet.accountId]?.list ?? []) + [made])
            maskedEmailSheet?.highlight = made.id
            maskedEmailSheet?.made = made.id
            copyToClipboard(made.email)
            setTransientStatus("Made \(made.email) and copied it")
            return true
        } catch {
            maskedEmailSheet?.error = errorMessage(error)
            await handleFailure(error, accountId: sheet.accountId, doing: .Action, reason: "masked email")
            return false
        }
    }

    /// Edit an address's site and note (#250): its fields, filled in with
    /// what it has; any other edit, unsaved, closes.
    func startMaskedEdit(_ address: MaskedAddress) {
        guard maskedEmailSheet?.work == .idle else { return }
        maskedEmailSheet?.editing = MaskedEdit(id: address.id, site: address.typedSite, note: address.note)
        maskedEmailSheet?.error = nil
    }

    func cancelMaskedEdit() {
        guard maskedEmailSheet?.work == .idle else { return }
        maskedEmailSheet?.editing = nil
    }

    func requestSaveMaskedEdit() {
        Task { await saveMaskedEdit() }
    }

    /// Save the edit's site and note; the list shows what the server took
    /// and the fields close. On a failure they stay as typed, the sheet says
    /// why, and the address keeps what it had. Returns whether it was saved.
    @discardableResult
    func saveMaskedEdit() async -> Bool {
        guard var sheet = maskedEmailSheet, sheet.work == .idle, let edit = sheet.editing else { return false }
        sheet.work = .editing(edit.id)
        sheet.error = nil
        maskedEmailSheet = sheet
        defer { maskedEmailSheet?.work = .idle }
        do {
            let purpose = try await store.editMaskedEmail(
                accountId: sheet.accountId, id: edit.id, site: edit.site, note: edit.note)
            var list = maskedByAccount[sheet.accountId]?.list ?? []
            if let i = list.firstIndex(where: { $0.id == edit.id }) {
                list[i] = list[i].with(purpose)
                setTransientStatus("Saved \(list[i].email): \(purpose.site ?? "no site given")")
            }
            maskedChanged(sheet.accountId, to: list)
            if maskedEmailSheet?.editing?.id == edit.id {
                maskedEmailSheet?.editing = nil
            }
            return true
        } catch {
            maskedEmailSheet?.error = "Couldn't save it: \(errorMessage(error))"
            await handleFailure(error, accountId: sheet.accountId, doing: .Action, reason: "masked email")
            return false
        }
    }

    func copyMaskedAddress(_ address: MaskedAddress) {
        copyToClipboard(address.email)
        setTransientStatus("Copied \(address.email)")
    }

    /// The sheet's sign-in offer: the browser sign-in Settings uses. The
    /// account connects again, and its next read finds Masked Email.
    func signInAgainForMaskedEmail(_ accountId: String) {
        maskedEmailSheet = nil
        reauthorizeFromSettings(accountId)
    }

    private func copyToClipboard(_ text: String) {
        #if os(macOS)
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        #else
        UIPasteboard.general.string = text
        #endif
    }
}

/// The open Masked Email sheet.
struct MaskedEmailSheet: Identifiable, Equatable {
    let accountId: String
    let label: String
    /// The address to show first and mark: opened from a message, or just made.
    var highlight: String?
    /// The address made last, so the form clears.
    var made: String?
    var work: Work = .idle
    /// The address whose site and note are being edited (#250).
    var editing: MaskedEdit?
    /// Why the last change didn't happen.
    var error: String?

    var id: String { accountId }

    enum Work: Equatable {
        case idle
        case changing(String)
        case creating
        /// An address's site and note being saved (#250).
        case editing(String)
    }
}

/// An address's site and note as they're typed (#250).
struct MaskedEdit: Equatable {
    let id: String
    var site: String
    var note: String
}
