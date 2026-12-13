import Foundation

/// A contact (#179, core `contacts`): one of a card's addresses, with the
/// card's name (empty if it has none).
struct Contact: Sendable, Hashable, Identifiable {
    let name: String
    let email: String

    var id: String { email.lowercased() }

    /// What choosing it fills in: `Name <address>`, quoted where it must
    /// be, or the bare address.
    var recipient: String { ffi_contact_recipient(ffi).toString() }

    /// Whether it's one `typed` asks for: its address, or a word of its
    /// name, starts with it, case aside. Blank matches every one.
    func matches(_ typed: String) -> Bool {
        ffi_contact_matches(ffi, RustString(typed))
    }

    var ffi: FfiContact {
        FfiContact(name: RustString(name), email: RustString(email))
    }
}

extension MailStore {
    /// Bring the account's cached contacts up to date with its server.
    func syncContacts(accountId: String) async throws -> FfiContactsSync {
        guard let session = sessions[accountId] else { throw MailStoreError.noSession }
        return try await session.sync_contacts()
    }

    /// Whether the account's session offers contacts; nothing is sent.
    func contactsOffered(accountId: String) throws -> Bool {
        guard let session = sessions[accountId] else { throw MailStoreError.noSession }
        return session.contacts_offered()
    }

    /// A few contacts for what's being typed in To or Cc.
    func suggestContacts(accountId: String, typed: String) async throws -> [Contact] {
        guard let session = sessions[accountId] else { throw MailStoreError.noSession }
        return Self.contacts(try await session.suggest_contacts(RustString(typed)))
    }

    /// Every contact of the account, named first, one per address.
    func contacts(accountId: String) async throws -> [Contact] {
        guard let session = sessions[accountId] else { throw MailStoreError.noSession }
        return Self.contacts(try await session.contacts())
    }

    nonisolated static func contacts(_ list: FfiContactList) -> [Contact] {
        (0..<list.contact_count()).compactMap { index in
            list.contact_at(index).map { Contact(name: $0.name.toString(), email: $0.email.toString()) }
        }
    }

    /// What's being typed in a recipient field: the entry after the last
    /// separator, trimmed.
    nonisolated static func typing(_ field: String) -> String {
        ffi_contact_typing(RustString(field)).toString()
    }

    /// The field with the entry being typed replaced by `contact`, and ", ".
    nonisolated static func complete(_ field: String, with contact: Contact) -> String {
        ffi_contact_complete(RustString(field), contact.ffi).toString()
    }
}
