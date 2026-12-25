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
        // A push through the relay (#311). New mail shows: it's the only
        // banner for a pushed account (the app's refresh leaves those out).
        // A verification code is sent back and not shown.
        if notification.request.trigger is UNPushNotificationTrigger {
            let userInfo = notification.request.content.userInfo
            PushRouter.arrived(userInfo)
            completionHandler(PushRouter.isVerification(userInfo) ? [] : [.banner, .list, .sound])
            return
        }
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
        if response.notification.request.trigger is UNPushNotificationTrigger {
            PushRouter.arrived(response.notification.request.content.userInfo)
        }
        completionHandler()
    }
}

/// Where the system's push callbacks reach the app's state (#311).
@MainActor
enum PushRouter {
    static weak var state: MailState?

    /// A push through the relay: only its ciphertext (`nl.c`) goes on.
    static func arrived(_ userInfo: [AnyHashable: Any]) {
        let carried = PushNotice.carried(in: userInfo)
        Task { await state?.remotePushArrived(carried: carried) }
    }

    /// A server's verification code: nothing to show. A push that can't be
    /// read shows as it came.
    static func isVerification(_ userInfo: [AnyHashable: Any]) -> Bool {
        guard let keys = try? PushKeychain.load(),
            case .verification = PushNotice(carried: PushNotice.carried(in: userInfo), keys: keys)
        else { return false }
        return true
    }
}

#if os(macOS)
final class PushAppDelegate: NSObject, NSApplicationDelegate {
    func application(_ application: NSApplication, didRegisterForRemoteNotificationsWithDeviceToken token: Data) {
        Task { await PushRouter.state?.pushTokenArrived(token) }
    }

    func application(_ application: NSApplication, didFailToRegisterForRemoteNotificationsWithError error: Error) {
        let message = error.localizedDescription
        Task { PushRouter.state?.pushRegistrationFailed(message) }
    }
}
#else
final class PushAppDelegate: NSObject, UIApplicationDelegate {
    func application(_ application: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken token: Data) {
        Task { await PushRouter.state?.pushTokenArrived(token) }
    }

    func application(_ application: UIApplication, didFailToRegisterForRemoteNotificationsWithError error: Error) {
        let message = error.localizedDescription
        Task { PushRouter.state?.pushRegistrationFailed(message) }
    }
}
#endif

/// Hosted unit tests must choose their scene before the real app creates
/// its state, update checker, push delegate or initial connection (#385).
@main
@MainActor
enum MailLaunch {
    static let isUnitTest =
        ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] != nil
        || NSClassFromString("XCTestCase") != nil

    static func main() {
        if isUnitTest {
            UnitTestHost.main()
        } else {
            NeverlightMailApp.main()
        }
    }
}

private struct UnitTestHost: App {
    var body: some Scene {
        WindowGroup { EmptyView() }
    }
}

struct NeverlightMailApp: App {
    // Static so the weak reference from UNUserNotificationCenter survives
    // App struct re-creation by SwiftUI.
    private static let notificationDelegate = NotificationDelegate()

    // Owned here so the main window and Settings share one state.
    @State private var state = MailState()
    #if os(macOS)
    @NSApplicationDelegateAdaptor(PushAppDelegate.self) private var pushDelegate
    @State private var updates = AppUpdates()
    #else
    @UIApplicationDelegateAdaptor(PushAppDelegate.self) private var pushDelegate
    #endif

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
                .task { PushRouter.state = state }
                // A mailto: link from another app (#330).
                .onOpenURL { url in state.openMailto(url) }
                .sheet(isPresented: $state.showingFirstRun, onDismiss: { state.finishFirstRun() }) {
                    FirstRunView(state: state, updates: updates)
                }
        }
        .defaultSize(width: 1100, height: 700)
        .commands {
            MailCommands()
            UpdateCommands(updates: updates)
        }

        Settings {
            TabView {
                AccountSettingsView(state: state)
                    .tabItem { Label("Accounts", systemImage: "person.crop.circle") }
                ReadingSettingsView(state: state)
                    .frame(width: 680, height: 460)
                    .tabItem { Label("Reading", systemImage: "envelope.open") }
                PushSettingsView(state: state)
                    .frame(width: 680, height: 460)
                    .tabItem { Label("Notifications", systemImage: "bell.badge") }
                SortingRulesView(state: state)
                    .frame(width: 680, height: 460)
                    .tabItem { Label("Rules", systemImage: "line.3.horizontal.decrease.circle") }
                UpdateSettingsView(updates: updates)
                    .frame(width: 680, height: 460)
                    .tabItem { Label("Updates", systemImage: "arrow.down.circle") }
            }
        }
        #else
        WindowGroup {
            ContentView(state: state)
                .task { PushRouter.state = state }
                // A mailto: link from another app (#330).
                .onOpenURL { url in state.openMailto(url) }
                .sheet(isPresented: $state.showingFirstRun, onDismiss: { state.finishFirstRun() }) {
                    FirstRunView(state: state)
                }
        }
        #endif
    }
}
