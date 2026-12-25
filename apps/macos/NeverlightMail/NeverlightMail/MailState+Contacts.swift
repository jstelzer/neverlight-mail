import Foundation

/// A compose field that takes recipients.
enum RecipientField: Hashable {
    case to, cc, bcc
}

/// What To or Cc suggests from the address book (#179), under one field at
/// a time. `asked` counts lookups, so an answer to an older one (typing went
/// on) is dropped.
struct ComposeSuggestions: Equatable {
    var field: RecipientField = .to
    var asked = 0
    var shown: [Contact] = []

    func under(_ field: RecipientField) -> [Contact] {
        self.field == field ? shown : []
    }
}

/// The address book sheet: an account's contacts, `nil` while loading.
struct ContactsSheet: Identifiable, Equatable {
    let accountId: String
    let label: String
    var contacts: [Contact]?

    var id: String { accountId }
}

/// Contacts (#179, core `contacts`). Each account's address books sync after
/// connecting and on every refresh, one sync at a time. Compose's To and Cc
/// suggest from them while typing; where an account's server offers them,
/// its sidebar header opens the address book.
extension MailState {
    func syncAllContacts() {
        for account in accounts {
            Task { await syncContacts(account.id) }
        }
    }

    func syncContacts(_ accountId: String) async {
        // Connecting and a refresh come close together; each starting its
        // own sync would fetch every book again.
        guard !contactsSyncing.contains(accountId) else { return }
        contactsSyncing.insert(accountId)
        defer { contactsSyncing.remove(accountId) }
        do {
            setContactsOffered(try await store.syncContacts(accountId: accountId) == .Synced, accountId)
        } catch MailStoreError.noSession {
            // Connecting syncs them.
        } catch {
            // The cached contacts stay, and the book with them where offered.
            if (try? await store.contactsOffered(accountId: accountId)) == true {
                setContactsOffered(true, accountId)
            }
            Self.logger.warning(
                "Syncing contacts for \(accountId, privacy: .public) failed: \(errorMessage(error))")
        }
    }

    /// What a sync found, unless the account was removed meanwhile.
    func setContactsOffered(_ offered: Bool, _ accountId: String) {
        if offered, !removedAccounts.contains(accountId) {
            contactsOffered.insert(accountId)
        } else {
            contactsOffered.remove(accountId)
        }
    }

    /// To, Cc or Bcc changed: look up what's being typed in it.
    func suggestRecipients(_ field: RecipientField) {
        composeSuggestions.asked += 1
        composeSuggestions.field = field
        composeSuggestions.shown = []
        let asked = composeSuggestions.asked
        let typed = MailStore.typing(recipients(field))
        guard !typed.isEmpty, let accountId = composeAccountId else { return }
        Task {
            do {
                let found = try await store.suggestContacts(accountId: accountId, typed: typed)
                guard composeSuggestions.asked == asked else { return }
                composeSuggestions.shown = found
            } catch {
                Self.logger.warning("Contact lookup failed: \(errorMessage(error))")
            }
        }
    }

    /// Fill in `contact` for the entry being typed in `field`.
    func chooseRecipient(_ contact: Contact, in field: RecipientField) {
        hideSuggestions()
        switch field {
        case .to: composeTo = MailStore.complete(composeTo, with: contact)
        case .cc: composeCc = MailStore.complete(composeCc, with: contact)
        case .bcc: composeBcc = MailStore.complete(composeBcc, with: contact)
        }
    }

    /// What `field` holds.
    private func recipients(_ field: RecipientField) -> String {
        switch field {
        case .to: composeTo
        case .cc: composeCc
        case .bcc: composeBcc
        }
    }

    /// Hide the suggestions, and drop any lookup still out.
    func hideSuggestions() {
        composeSuggestions.asked += 1
        composeSuggestions.shown = []
    }

    func openContacts(_ accountId: String) {
        let label = accounts.first(where: { $0.id == accountId })?.label ?? accountId
        contactsSheet = ContactsSheet(accountId: accountId, label: label)
        Task {
            do {
                let list = try await store.contacts(accountId: accountId)
                guard contactsSheet?.accountId == accountId else { return }
                contactsSheet?.contacts = list
            } catch {
                Self.logger.warning("Reading contacts failed: \(errorMessage(error))")
                if contactsSheet?.accountId == accountId {
                    contactsSheet?.contacts = []
                }
            }
        }
    }

    /// Close the address book and open compose from its account to `contact`.
    func write(to contact: Contact, from accountId: String) {
        contactsSheet = nil
        guard !isComposing else { return }
        newCompose()
        composeAccountId = accountId
        if let account = accounts.first(where: { $0.id == accountId }) {
            composeFrom = account.senderAddresses.first ?? account.email
        }
        composeTo = MailStore.complete("", with: contact)
    }
}
