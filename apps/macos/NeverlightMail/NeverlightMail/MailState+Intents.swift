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

    func requestSearch(_ query: String) {
        let opId = beginOperation("search", ["query": query])
        Task {
            await store.cancelFolderIntentTask()
            await store.scheduleLatestSearchIntent {
                await self.performSearch(query, opId: opId)
            }
        }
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
    func enqueueRefresh(force: Bool, changedTypes: String? = nil) async -> RefreshRequestDecision {
        let opId = beginOperation("refresh")
        let decision = await store.requestRefreshDecision(force: force, now: Date())
        await projectRefreshLaneDiagnostics(opId: opId)
        switch decision {
        case .queued:
            trace(opId, "queued-while-refreshing")
            return decision
        case .throttled(let elapsed):
            trace(opId, "throttled", ["elapsed": String(format: "%.2f", elapsed)])
            return decision
        case .startNow:
            break
        }
        let types = changedTypes
        await store.scheduleLatestRefreshIntent {
            await self.refresh(opId: opId, changedTypes: types)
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
}
