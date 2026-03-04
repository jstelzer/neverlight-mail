// Generated swift-bridge wrapper classes are pointer-backed FFI handles.
// We explicitly treat them as sendable across callback boundaries.
extension FfiImapSession: @unchecked Sendable {}
extension FfiFolderList: @unchecked Sendable {}
extension FfiMessageList: @unchecked Sendable {}
extension FfiBodyResult: @unchecked Sendable {}
