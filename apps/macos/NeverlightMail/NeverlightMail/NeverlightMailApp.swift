import SwiftUI
#if os(iOS)
import BackgroundTasks
#endif

@main
struct NeverlightMailApp: App {
    init() {
        #if os(iOS)
        BGTaskScheduler.shared.register(
            forTaskWithIdentifier: MailState.backgroundTaskIdentifier,
            using: nil
        ) { task in
            let bgTask = task as! BGAppRefreshTask
            // Reschedule immediately
            MailState.scheduleBackgroundRefresh()

            let state = MailState()
            let op = Task {
                await state.connect()
                await state.backgroundRefresh()
                bgTask.setTaskCompleted(success: true)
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
            ContentView()
                .frame(minWidth: 800, minHeight: 500)
        }
        .defaultSize(width: 1100, height: 700)
        .commands {
            MailCommands()
        }
        #else
        WindowGroup {
            ContentView()
        }
        #endif
    }
}
