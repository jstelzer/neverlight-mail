import Foundation
import OSLog
import SwiftUI
import UserNotifications

#if os(macOS)
import AppKit
#else
import UIKit
import BackgroundTasks
#endif

extension MailState {
    // MARK: - Backfill

    /// Starts history sync for every account. Only accounts that opt in
    /// (`history_sync` in the config) sync anything.
    func startBackfillForAllAccounts() {
        for account in accounts {
            startBackfill(accountId: account.id)
        }
    }

    func startBackfill(accountId: String) {
        backfillTasks[accountId]?.cancel()
        let opId = beginOperation("backfill", ["accountId": accountId])
        backfillTasks[accountId] = Task { [weak self] in
            guard let self else { return }
            await self.store.startBackfill(accountId: accountId) { [weak self] event in
                guard let self else { return }
                self.handleBackfillEvent(event, opId: opId)
            }
            self.backfillTasks.removeValue(forKey: accountId)
        }
    }

    func handleBackfillEvent(_ event: MailStore.BackfillEvent, opId: String) {
        switch event.kind {
        case .started(let mailboxCount):
            trace(opId, "started", ["mailboxes": String(mailboxCount)])
            diagnosticsBackfillActive += 1
        case .folderDone(let mailboxId):
            trace(opId, "folder-done", ["folder": folderName(for: mailboxId) ?? mailboxId])
        case .error(let mailboxId, let message):
            let folder = mailboxId.map { folderName(for: $0) ?? $0 } ?? "-"
            trace(opId, "error", ["folder": folder, "error": message])
        case .finished:
            trace(opId, "finished")
            diagnosticsBackfillActive = max(0, diagnosticsBackfillActive - 1)
        case .paused:
            trace(opId, "paused")
            diagnosticsBackfillPaused = true
        case .resumed:
            trace(opId, "resumed")
            diagnosticsBackfillPaused = false
        }
    }

    func cancelAllBackfill() {
        for task in backfillTasks.values {
            task.cancel()
        }
        backfillTasks.removeAll()
        Task { await store.cancelBackfillTasks() }
        diagnosticsBackfillActive = 0
        diagnosticsBackfillPaused = false
    }

    private func folderName(for mailboxId: String) -> String? {
        for folders in foldersByAccount.values {
            if let folder = folders.first(where: { $0.mailboxId == mailboxId }) {
                return folder.name
            }
        }
        return nil
    }
}
