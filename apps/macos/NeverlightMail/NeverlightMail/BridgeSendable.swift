// Generated swift-bridge wrapper classes are pointer-backed FFI handles.
// We explicitly treat them as sendable across callback boundaries.
extension FfiJmapSession: @unchecked Sendable {}
extension FfiFolderList: @unchecked Sendable {}
extension FfiMessageList: @unchecked Sendable {}
extension FfiThreadList: @unchecked Sendable {}
extension FfiBodyResult: @unchecked Sendable {}

// Transparent structs containing RustString (a class) need explicit Sendable
// so they can cross async boundaries in generated swift-bridge wrappers.
extension FfiOAuthStartResult: @unchecked Sendable {}
extension FfiTokenResult: @unchecked Sendable {}
extension FfiOAuthCallback: @unchecked Sendable {}

// Shared enums are plain values, but the generated type doesn't declare it.
extension FfiBackfillStep: @unchecked Sendable {}
extension FfiIssuerParameter: @unchecked Sendable {}
