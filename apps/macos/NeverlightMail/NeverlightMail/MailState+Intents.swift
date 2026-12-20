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
    // MARK: - Intent Request Handlers

    func requestFolderSelection(_ folder: FolderInfo) {
        let opId = beginOperation(
            "select-folder",
            ["folder": folder.name, "mailboxId": folder.mailboxId, "accountId": folder.accountId]
        )
        isSearching = false
        searchQuery = ""
        resetSearchResults()
        Task {
            await store.cancelSearchIntentTask()
            _ = await store.beginSearchGeneration()
            await store.scheduleLatestFolderIntent {
                await self.selectFolder(folder, opId: opId)
            }
        }
    }

    func requestMessageSelection(_ message: MessageInfo) {
        let opId = beginOperation(
            "select-message",
            ["id": message.id, "mailboxId": message.mailboxId]
        )
        Task {
            await store.scheduleLatestMessageIntent {
                await self.selectMessage(message, opId: opId)
            }
        }
    }

    func requestLoadMoreThreads() {
        Task { await loadMoreThreads() }
    }

    /// Typing searches the cache (`.skip`); Return asks the servers too.
    func requestSearch(_ query: String, servers: SearchServers) {
        let opId = beginOperation("search", ["query": query])
        Task {
            await store.cancelFolderIntentTask()
            await store.scheduleLatestSearchIntent {
                await self.performSearch(query, servers: servers, opId: opId)
            }
        }
    }

    /// The search again in the order now chosen.
    func requestSearchOrder() {
        guard isSearching else { return }
        requestSearch(searchQuery, servers: searchAsked)
    }

    func requestLoadMoreSearch() {
        Task { await loadMoreSearch() }
    }

    func requestRefresh(force: Bool = false) {
        Task { _ = await enqueueRefresh(force: force) }
    }

    func requestRefreshAndWait(force: Bool = false) async {
        let baseline = (await store.refreshLaneSnapshot()).completionCount
        let decision = await enqueueRefresh(force: force)
        let required = RefreshAwaitPlanner.requiredCompletions(for: decision)
        guard required > 0 else { return }
        let target = baseline + required
        while true {
            if Task.isCancelled {
                return
            }
            let lane = await store.refreshLaneSnapshot()
            if lane.completionCount >= target {
                return
            }
            if !lane.isRefreshing, !lane.refreshPending, lane.completionCount > baseline {
                return
            }
            try? await Task.sleep(for: .milliseconds(20))
        }
    }

    @discardableResult
    func enqueueRefresh(
        force: Bool, changedTypes: String? = nil, accountId: String? = nil
    ) async -> RefreshRequestDecision {
        let opId = beginOperation("refresh")
        let decision = await store.requestRefreshDecision(force: force)
        var onlyAccount = accountId
        switch decision {
        case .queued:
            trace(opId, "queued-while-refreshing")
            await projectRefreshLaneDiagnostics(opId: opId)
            return decision
        case .throttled(let elapsed):
            trace(opId, "throttled", ["elapsed": String(format: "%.2f", elapsed)])
            await projectRefreshLaneDiagnostics(opId: opId)
            return decision
        case .restarted:
            diagnosticsRefreshStuckCount += 1
            trace(opId, "restarted-stuck-refresh")
            // The stuck refresh may have been another account's: fetch all.
            onlyAccount = nil
        case .startNow:
            break
        }
        await projectRefreshLaneDiagnostics(opId: opId)
        let types = changedTypes
        let account = onlyAccount
        await store.scheduleLatestRefreshIntent {
            await self.refresh(opId: opId, changedTypes: types, accountId: account)
        }
        return decision
    }

    func requestScenePhase(_ phase: ScenePhase) {
        Task {
            await store.scheduleLatestLifecycleIntent(.scenePhase) {
                await self.handleScenePhase(phase)
            }
        }
    }

    func requestReconnect() {
        Task {
            await store.scheduleLatestLifecycleIntent(.reconnect) {
                await self.reconnect()
            }
        }
    }

    func requestSubmitSetup() {
        Task {
            await store.scheduleLatestLifecycleIntent(.submitSetup) {
                await self.submitSetup()
            }
        }
    }

    func requestSaveSetup() {
        Task {
            await store.scheduleLatestLifecycleIntent(.saveSetup) {
                await self.saveSetup()
            }
        }
    }

    func requestOAuthSetup() {
        Task {
            await store.scheduleLatestLifecycleIntent(.oauthSetup) {
                await self.submitOAuthSetup()
            }
        }
    }

    func requestSubmitToken() {
        Task {
            await store.scheduleLatestLifecycleIntent(.submitToken) {
                await self.submitToken()
            }
        }
    }

    func requestOAuthReauth() {
        Task {
            await store.scheduleLatestLifecycleIntent(.oauthReauth) {
                await self.submitOAuthReauth()
            }
        }
    }

    func requestRefreshDiagnosticsSnapshot() {
        Task {
            await store.scheduleLatestLifecycleIntent(.refreshDiagnostics) {
                await self.refreshDiagnosticsSnapshot()
            }
        }
    }

    // MARK: - Message Action Requests

    func requestDeleteMessage(_ message: MessageInfo) {
        switch MailboxIntentLanePlanner.lane(for: .delete) {
        case .mutation:
            enqueueMailboxMutation { await self.deleteMessage(message) }
        case .flag:
            enqueueMailboxFlag { await self.deleteMessage(message) }
        }
    }

    func requestMoveMessage(_ message: MessageInfo, to destination: FolderInfo) {
        switch MailboxIntentLanePlanner.lane(for: .move) {
        case .mutation:
            enqueueMailboxMutation { await self.moveMessage(message, to: destination) }
        case .flag:
            enqueueMailboxFlag { await self.moveMessage(message, to: destination) }
        }
    }

    /// A message dropped on a folder: false refuses it, so the row springs back.
    func acceptDrop(of message: MessageInfo, on folder: FolderInfo) -> Bool {
        if let refusal = MailStore.accountRefusal(message, to: folder) {
            status = refusal
            return false
        }
        guard message.mailboxId != folder.mailboxId else { return false }
        requestMoveMessage(message, to: folder)
        return true
    }

    func requestToggleRead(_ message: MessageInfo) {
        switch MailboxIntentLanePlanner.lane(for: .toggleRead) {
        case .mutation:
            enqueueMailboxMutation { await self.toggleRead(message) }
        case .flag:
            enqueueMailboxFlag { await self.toggleRead(message) }
        }
    }

    func requestToggleStar(_ message: MessageInfo) {
        switch MailboxIntentLanePlanner.lane(for: .toggleStar) {
        case .mutation:
            enqueueMailboxMutation { await self.toggleStar(message) }
        case .flag:
            enqueueMailboxFlag { await self.toggleStar(message) }
        }
    }

    /// Archive: move to the message's account's Archive (by role, #12).
    func requestArchiveMessage(_ message: MessageInfo) {
        let folders = foldersByAccount[message.accountId] ?? []
        guard let archive = folders.first(where: { $0.role == "archive" }) else {
            setTransientStatus("This account has no Archive folder")
            return
        }
        requestMoveMessage(message, to: archive)
    }

    /// Select the next (or previous) conversation in the list (#12).
    func selectAdjacentMessage(_ step: ListStep) {
        guard !messages.isEmpty else { return }
        let current = selectedMessage.flatMap { selected in messages.firstIndex(where: { $0.id == selected.id }) }
        let next: Int
        switch (current, step) {
        case (nil, _): next = 0
        case (let i?, .next): next = min(i + 1, messages.count - 1)
        case (let i?, .previous): next = max(i - 1, 0)
        }
        selectedMessage = messages[next]
    }

    /// Whether the triage commands apply: a conversation is selected and
    /// compose isn't open (its keys are compose's).
    var canTriage: Bool {
        selectedMessage != nil && !isComposing
    }
}

/// A step through the conversation list.
enum ListStep {
    case next
    case previous
}
