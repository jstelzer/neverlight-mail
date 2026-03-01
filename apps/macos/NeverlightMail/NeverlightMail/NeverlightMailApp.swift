import SwiftUI

@main
struct NeverlightMailApp: App {
    var body: some Scene {
        Window("Neverlight Mail", id: "main") {
            ContentView()
                .frame(minWidth: 800, minHeight: 500)
        }
        .defaultSize(width: 1100, height: 700)
        .commands {
            MailCommands()
        }
    }
}
