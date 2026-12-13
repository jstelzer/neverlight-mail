import Foundation

/// A message's own HTML (#35), as core prepared it.
enum OriginalContent: Sendable, Equatable {
    /// The HTML and its parts by content-id.
    case html(String, parts: [String: OriginalPart])
    /// The message has no HTML part.
    case noHTML
    /// The HTML can't be prepared; core's reason.
    case unshowable(String)
}

extension OriginalPart: Equatable {
    static func == (lhs: OriginalPart, rhs: OriginalPart) -> Bool {
        lhs.mimeType == rhs.mimeType && lhs.data == rhs.data
    }
}

extension MailStore {
    /// Fetch a message's original from the server; nothing is cached.
    func fetchOriginal(accountId: String, emailId: String) async throws -> OriginalContent {
        guard let session = sessions[accountId] else {
            throw MailStoreError.accountSessionMissing(accountId)
        }
        return Self.original(try await session.fetch_original(emailId))
    }

    nonisolated static func original(_ ffi: FfiOriginal) -> OriginalContent {
        switch ffi.kind() {
        case .NoHtml:
            return .noHTML
        case .Unshowable:
            return .unshowable(ffi.unshowable_reason().toString())
        case .Html:
            var parts: [String: OriginalPart] = [:]
            for i in 0..<ffi.part_count() {
                let bytes = ffi.part_data(i)
                parts[ffi.part_content_id(i).toString()] = OriginalPart(
                    mimeType: ffi.part_mime_type(i).toString(),
                    data: Data(bytes: bytes.as_ptr(), count: bytes.count))
            }
            return .html(ffi.html().toString(), parts: parts)
        }
    }
}
