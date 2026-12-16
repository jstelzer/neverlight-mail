import Foundation

/// One of an account's masked addresses (#177, core `masked_email`).
struct MaskedAddress: Sendable, Equatable, Identifiable {
    let id: String
    let email: String
    var state: MaskedAddressState
    /// The site it was made for, else its note; `nil` for neither.
    var site: String?
    /// The site as an edit starts from: example.com, or the whole origin
    /// when it isn't https://; empty for none (#250).
    var typedSite: String
    var note: String

    /// This address, for `purpose` after an edit the server took.
    func with(_ purpose: MaskedPurpose) -> MaskedAddress {
        var edited = self
        edited.site = purpose.site
        edited.typedSite = purpose.typedSite
        edited.note = purpose.note
        return edited
    }
}

/// What a masked address is for after an edit (#250): as `MaskedAddress`
/// has its site and note.
struct MaskedPurpose: Sendable, Equatable {
    let site: String?
    let typedSite: String
    let note: String
}

enum MaskedAddressState: Sendable, Equatable {
    /// Made, no mail yet.
    case pending
    case enabled
    /// Its mail goes to Trash.
    case disabled
    /// Its mail bounces.
    case deleted

    var label: String {
        switch self {
        case .pending: "New"
        case .enabled: "On"
        case .disabled: "Off: mail goes to Trash"
        case .deleted: "Deleted: mail bounces"
        }
    }
}

/// What the app knows of an account's masked addresses.
enum MaskedEmailStatus: Sendable, Equatable {
    /// Its server, or its sign-in, doesn't offer Masked Email.
    case notOffered
    /// A browser sign-in from before the app asked for Masked Email (#176):
    /// a new sign-in may get it.
    case signInAgain
    case known([MaskedAddress])

    var list: [MaskedAddress] {
        guard case .known(let list) = self else { return [] }
        return list
    }

    /// Whether the sidebar offers it: the list, or the sign-in that may get it.
    var shown: Bool {
        self != .notOffered
    }
}

extension MailStore {
    /// Whether the account offers Masked Email, decided when it connected.
    func maskedAccess(accountId: String) throws -> FfiMaskedAccess {
        guard let session = sessions[accountId] else { throw MailStoreError.noSession }
        return session.masked_email_access()
    }

    func cachedMaskedEmails(accountId: String) async throws -> [MaskedAddress] {
        guard let session = sessions[accountId] else { throw MailStoreError.noSession }
        return Self.maskedAddresses(try await session.cached_masked_emails())
    }

    func maskedEmails(accountId: String) async throws -> [MaskedAddress] {
        guard let session = sessions[accountId] else { throw MailStoreError.noSession }
        return Self.maskedAddresses(try await session.masked_emails())
    }

    func setMaskedState(accountId: String, id: String, state: MaskedAddressState) async throws {
        guard let session = sessions[accountId] else { throw MailStoreError.noSession }
        _ = try await session.set_masked_state(RustString(id), Self.ffiState(state))
    }

    /// A new address, enabled, for `site` as typed (example.com or a URL)
    /// with `note`. Throws `Failed` naming what isn't a site.
    func createMaskedEmail(accountId: String, site: String, note: String) async throws -> MaskedAddress {
        guard let session = sessions[accountId] else { throw MailStoreError.noSession }
        return Self.maskedAddress(try await session.create_masked_email(RustString(site), RustString(note)))
    }

    /// Change an address's site and note, as typed (example.com or a URL;
    /// either may be blank, not both). Throws `Failed` naming what isn't a site.
    func editMaskedEmail(accountId: String, id: String, site: String, note: String) async throws -> MaskedPurpose {
        guard let session = sessions[accountId] else { throw MailStoreError.noSession }
        return Self.maskedPurpose(
            try await session.edit_masked_email(RustString(id), RustString(site), RustString(note)))
    }

    nonisolated static func maskedPurpose(_ p: FfiMaskedPurpose) -> MaskedPurpose {
        MaskedPurpose(site: p.site?.toString(), typedSite: p.typed_site.toString(), note: p.description.toString())
    }

    nonisolated static func maskedAddresses(_ list: FfiMaskedList) -> [MaskedAddress] {
        (0..<list.masked_count()).compactMap { list.masked_at($0).map(maskedAddress) }
    }

    nonisolated static func maskedAddress(_ m: FfiMaskedEmail) -> MaskedAddress {
        MaskedAddress(
            id: m.id.toString(),
            email: m.email.toString(),
            state: maskedState(m.state),
            site: m.site?.toString(),
            typedSite: m.typed_site.toString(),
            note: m.description.toString()
        )
    }

    nonisolated static func maskedState(_ state: FfiMaskedState) -> MaskedAddressState {
        switch state {
        case .Pending: .pending
        case .Enabled: .enabled
        case .Disabled: .disabled
        case .Deleted: .deleted
        }
    }

    nonisolated static func ffiState(_ state: MaskedAddressState) -> FfiMaskedState {
        switch state {
        case .pending: .Pending
        case .enabled: .Enabled
        case .disabled: .Disabled
        case .deleted: .Deleted
        }
    }
}
