import SwiftUI

struct ContentView: View {
    @State private var status = "Ready"
    @State private var folders: [String] = []
    @State private var isConnecting = false

    var body: some View {
        VStack(spacing: 16) {
            Text(status)
                .font(.headline)
                .padding()

            if !folders.isEmpty {
                List(folders, id: \.self) { folder in
                    Text(folder)
                }
            }

            Spacer()

            Button("Connect") {
                Task { await connect() }
            }
            .disabled(isConnecting)
            .padding()
        }
        .frame(minWidth: 400, minHeight: 500)
    }

    func connect() async {
        isConnecting = true
        defer { isConnecting = false }

        status = "Resolving accounts..."
        do {
            let accounts = try ffi_resolve_accounts()
            guard accounts.account_count() > 0, let first = accounts.account_at(0) else {
                status = "No accounts configured"
                return
            }
            let accountId = first.id.toString()
            let label = first.label.toString()

            status = "Connecting \(label)..."
            let session = try await ffi_connect_account(accountId)

            status = "Fetching folders..."
            let folderList = try await session.fetch_folders()

            var folderNames: [String] = []
            for i in 0..<folderList.folder_count() {
                if let folder = folderList.folder_at(i) {
                    folderNames.append(folder.name.toString())
                }
            }
            folders = folderNames
            status = "Connected — \(folders.count) folders"
        } catch {
            status = "Error: \(error)"
        }
    }
}
