import SwiftUI
import UserNotifications

#if os(iOS)
import BackgroundTasks
#endif

/// Allow notifications to display even when the app is in the foreground
class NotificationDelegate: NSObject, @preconcurrency UNUserNotificationCenterDelegate {
    @MainActor
    func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        willPresent notification: UNNotification,
        withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        completionHandler([.banner, .sound, .badge])
    }

    @MainActor
    func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        didReceive response: UNNotificationResponse,
        withCompletionHandler completionHandler: @escaping () -> Void
    ) {
        #if os(macOS)
        NSApp.activate(ignoringOtherApps: true)
        #endif
        completionHandler()
    }
}

@main
struct NeverlightMailApp: App {
    // Static so the weak reference from UNUserNotificationCenter survives
    // App struct re-creation by SwiftUI.
    private static let notificationDelegate = NotificationDelegate()

    // Owned here so the main window and Settings share one state.
    @State private var state = MailState()

    init() {
        UNUserNotificationCenter.current().delegate = Self.notificationDelegate

        #if os(iOS)
        BGTaskScheduler.shared.register(
            forTaskWithIdentifier: MailState.backgroundTaskIdentifier,
            using: nil
        ) { task in
            let bgTask = task as! BGAppRefreshTask
            // Reschedule immediately
            MailState.scheduleBackgroundRefresh()

            let op = Task {
                await MailState.backgroundRefreshWithCachedBaseline()
                bgTask.setTaskCompleted(success: !Task.isCancelled)
            }
            bgTask.expirationHandler = {
                op.cancel()
                bgTask.setTaskCompleted(success: false)
            }
        }
        #endif
    }

    var body: some Scene {
        #if os(macOS)
        Window("Neverlight Mail", id: "main") {
            ContentView(state: state)
                .frame(minWidth: 800, minHeight: 500)
        }
        .defaultSize(width: 1100, height: 700)
        .commands {
            MailCommands()
        }

        Settings {
            AccountSettingsView(state: state)
        }
        #else
        WindowGroup {
            ContentView(state: state)
        }
        #endif
    }
}
