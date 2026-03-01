import SwiftUI

struct ContentView: View {
    @State private var state = MailState()

    var body: some View {
        NavigationSplitView {
            SidebarView(state: state)
        } content: {
            MessageListView(state: state)
        } detail: {
            MessagePreview(state: state)
        }
        .task { await state.connect() }
    }
}
