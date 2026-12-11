import Foundation

extension MailStore {
    // MARK: - Generation / Ticket Management

    func beginFolderSelectionGeneration() -> UInt64 {
        folderSelectionGeneration &+= 1
        return folderSelectionGeneration
    }

    func isCurrentFolderSelectionGeneration(_ generation: UInt64) -> Bool {
        generation == folderSelectionGeneration
    }

    func beginMessageSelectionGeneration() -> UInt64 {
        messageSelectionGeneration &+= 1
        return messageSelectionGeneration
    }

    func isCurrentMessageSelectionGeneration(_ generation: UInt64) -> Bool {
        generation == messageSelectionGeneration
    }

    func beginSearchGeneration() -> UInt64 {
        searchGeneration &+= 1
        return searchGeneration
    }

    func isCurrentSearchGeneration(_ generation: UInt64) -> Bool {
        generation == searchGeneration
    }

    func invalidateOperationGenerations() {
        folderSelectionGeneration &+= 1
        messageSelectionGeneration &+= 1
        searchGeneration &+= 1
        operationGeneration &+= 1
    }

    private func isCurrentOperationGeneration(_ generation: UInt64) -> Bool {
        generation == operationGeneration
    }

    func beginOperationTicket() -> MailStoreOperationTicket {
        MailStoreOperationTicket(generation: operationGeneration)
    }

    func isCurrentOperationTicket(_ ticket: MailStoreOperationTicket) -> Bool {
        isCurrentOperationGeneration(ticket.generation)
    }

    func beginFolderSelectionTicket() -> MailStoreFolderSelectionTicket {
        MailStoreFolderSelectionTicket(
            laneGeneration: beginFolderSelectionGeneration(),
            operationGeneration: operationGeneration
        )
    }

    func isCurrentFolderSelectionTicket(_ ticket: MailStoreFolderSelectionTicket) -> Bool {
        isCurrentFolderSelectionGeneration(ticket.laneGeneration)
            && isCurrentOperationGeneration(ticket.operationGeneration)
    }

    func beginMessageSelectionTicket() -> MailStoreMessageSelectionTicket {
        MailStoreMessageSelectionTicket(
            laneGeneration: beginMessageSelectionGeneration(),
            operationGeneration: operationGeneration
        )
    }

    func isCurrentMessageSelectionTicket(_ ticket: MailStoreMessageSelectionTicket) -> Bool {
        isCurrentMessageSelectionGeneration(ticket.laneGeneration)
            && isCurrentOperationGeneration(ticket.operationGeneration)
    }

    func beginSearchTicket() -> MailStoreSearchTicket {
        MailStoreSearchTicket(
            laneGeneration: beginSearchGeneration(),
            operationGeneration: operationGeneration
        )
    }

    func isCurrentSearchTicket(_ ticket: MailStoreSearchTicket) -> Bool {
        isCurrentSearchGeneration(ticket.laneGeneration)
            && isCurrentOperationGeneration(ticket.operationGeneration)
    }
}
