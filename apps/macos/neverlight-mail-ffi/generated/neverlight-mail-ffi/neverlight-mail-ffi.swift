public func ffi_resolve_accounts() throws -> FfiAccountList {
    try { let val = __swift_bridge__$ffi_resolve_accounts(); switch val.tag { case __swift_bridge__$ResultFfiAccountListAndFfiError$ResultOk: return FfiAccountList(ptr: val.payload.ok) case __swift_bridge__$ResultFfiAccountListAndFfiError$ResultErr: throw val.payload.err.intoSwiftRepr() default: fatalError() } }()
}
public func ffi_store_token<GenericIntoRustString: IntoRustString>(_ username: GenericIntoRustString, _ jmap_url: GenericIntoRustString, _ token: GenericIntoRustString) throws -> () {
    try { let val = __swift_bridge__$ffi_store_token({ let rustString = username.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = jmap_url.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = token.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); switch val.tag { case __swift_bridge__$ResultVoidAndFfiError$ResultOk: return case __swift_bridge__$ResultVoidAndFfiError$ResultErr: throw val.payload.err.intoSwiftRepr() default: fatalError() } }()
}
public func ffi_connect_account<GenericIntoRustString: IntoRustString>(_ account_id: GenericIntoRustString) async throws -> FfiJmapSession {
    func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiJmapSessionAndFfiError) {
        let wrapper = Unmanaged<CbWrapper$ffi_connect_account>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
        switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiJmapSessionAndFfiError$ResultOk: wrapper.cb(.success(FfiJmapSession(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiJmapSessionAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
    }

    return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiJmapSession, Error>) in
        let callback = { rustFnRetVal in
            continuation.resume(with: rustFnRetVal)
        }

        let wrapper = CbWrapper$ffi_connect_account(cb: callback)
        let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

        __swift_bridge__$ffi_connect_account(wrapperPtr, onComplete, { let rustString = account_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
    })
}
class CbWrapper$ffi_connect_account {
    var cb: (Result<FfiJmapSession, Error>) -> ()

    public init(cb: @escaping (Result<FfiJmapSession, Error>) -> ()) {
        self.cb = cb
    }
}
public func ffi_account_settings() throws -> FfiAccountSettingsList {
    try { let val = __swift_bridge__$ffi_account_settings(); switch val.tag { case __swift_bridge__$ResultFfiAccountSettingsListAndFfiError$ResultOk: return FfiAccountSettingsList(ptr: val.payload.ok) case __swift_bridge__$ResultFfiAccountSettingsListAndFfiError$ResultErr: throw val.payload.err.intoSwiftRepr() default: fatalError() } }()
}
public func ffi_save_account_settings<GenericIntoRustString: IntoRustString>(_ settings: FfiAccountSettings, _ token: GenericIntoRustString) throws -> () {
    try { let val = __swift_bridge__$ffi_save_account_settings(settings.intoFfiRepr(), { let rustString = token.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); switch val.tag { case __swift_bridge__$ResultVoidAndFfiError$ResultOk: return case __swift_bridge__$ResultVoidAndFfiError$ResultErr: throw val.payload.err.intoSwiftRepr() default: fatalError() } }()
}
public func ffi_oauth_reauth_info<GenericIntoRustString: IntoRustString>(_ account_id: GenericIntoRustString) throws -> FfiOAuthReauthInfo {
    try { let val = __swift_bridge__$ffi_oauth_reauth_info({ let rustString = account_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); switch val.tag { case __swift_bridge__$ResultFfiOAuthReauthInfoAndFfiError$ResultOk: return val.payload.ok.intoSwiftRepr() case __swift_bridge__$ResultFfiOAuthReauthInfoAndFfiError$ResultErr: throw val.payload.err.intoSwiftRepr() default: fatalError() } }()
}
public func ffi_load_cached_folders<GenericIntoRustString: IntoRustString>(_ account_id: GenericIntoRustString) async throws -> FfiFolderList {
    func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiFolderListAndFfiError) {
        let wrapper = Unmanaged<CbWrapper$ffi_load_cached_folders>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
        switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiFolderListAndFfiError$ResultOk: wrapper.cb(.success(FfiFolderList(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiFolderListAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
    }

    return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiFolderList, Error>) in
        let callback = { rustFnRetVal in
            continuation.resume(with: rustFnRetVal)
        }

        let wrapper = CbWrapper$ffi_load_cached_folders(cb: callback)
        let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

        __swift_bridge__$ffi_load_cached_folders(wrapperPtr, onComplete, { let rustString = account_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
    })
}
class CbWrapper$ffi_load_cached_folders {
    var cb: (Result<FfiFolderList, Error>) -> ()

    public init(cb: @escaping (Result<FfiFolderList, Error>) -> ()) {
        self.cb = cb
    }
}
public func ffi_thread_page_size() -> UInt32 {
    __swift_bridge__$ffi_thread_page_size()
}
public func ffi_oauth_start<GenericIntoRustString: IntoRustString>(_ jmap_url: GenericIntoRustString, _ redirect_uri: GenericIntoRustString) async throws -> FfiOAuthStartResult {
    func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiOAuthStartResultAndFfiError) {
        let wrapper = Unmanaged<CbWrapper$ffi_oauth_start>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
        switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiOAuthStartResultAndFfiError$ResultOk: wrapper.cb(.success(rustFnRetVal.payload.ok.intoSwiftRepr())) case __swift_bridge__$ResultFfiOAuthStartResultAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
    }

    return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiOAuthStartResult, Error>) in
        let callback = { rustFnRetVal in
            continuation.resume(with: rustFnRetVal)
        }

        let wrapper = CbWrapper$ffi_oauth_start(cb: callback)
        let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

        __swift_bridge__$ffi_oauth_start(wrapperPtr, onComplete, { let rustString = jmap_url.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = redirect_uri.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
    })
}
class CbWrapper$ffi_oauth_start {
    var cb: (Result<FfiOAuthStartResult, Error>) -> ()

    public init(cb: @escaping (Result<FfiOAuthStartResult, Error>) -> ()) {
        self.cb = cb
    }
}
public func ffi_oauth_complete(_ response: FfiOAuthCallback) async throws -> FfiTokenResult {
    func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiTokenResultAndFfiError) {
        let wrapper = Unmanaged<CbWrapper$ffi_oauth_complete>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
        switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiTokenResultAndFfiError$ResultOk: wrapper.cb(.success(rustFnRetVal.payload.ok.intoSwiftRepr())) case __swift_bridge__$ResultFfiTokenResultAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
    }

    return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiTokenResult, Error>) in
        let callback = { rustFnRetVal in
            continuation.resume(with: rustFnRetVal)
        }

        let wrapper = CbWrapper$ffi_oauth_complete(cb: callback)
        let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

        __swift_bridge__$ffi_oauth_complete(wrapperPtr, onComplete, response.intoFfiRepr())
    })
}
class CbWrapper$ffi_oauth_complete {
    var cb: (Result<FfiTokenResult, Error>) -> ()

    public init(cb: @escaping (Result<FfiTokenResult, Error>) -> ()) {
        self.cb = cb
    }
}
public func ffi_new_attachments() -> FfiOutgoingAttachments {
    FfiOutgoingAttachments(ptr: __swift_bridge__$ffi_new_attachments())
}
public func ffi_attachment_refusal_local<GenericIntoRustString: IntoRustString>(_ attached_bytes: UInt64, _ filename: GenericIntoRustString, _ size: UInt64) -> Optional<RustString> {
    { let val = __swift_bridge__$ffi_attachment_refusal_local(attached_bytes, { let rustString = filename.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), size); if val != nil { return RustString(ptr: val!) } else { return nil } }()
}
public func ffi_fixture_folders() -> FfiFolderList {
    FfiFolderList(ptr: __swift_bridge__$ffi_fixture_folders())
}
public func ffi_fixture_senders() -> FfiSenders {
    FfiSenders(ptr: __swift_bridge__$ffi_fixture_senders())
}
public func ffi_fixture_messages() -> FfiMessageList {
    FfiMessageList(ptr: __swift_bridge__$ffi_fixture_messages())
}
public func ffi_fixture_threads() -> FfiThreadList {
    FfiThreadList(ptr: __swift_bridge__$ffi_fixture_threads())
}
public func ffi_fixture_accounts() -> FfiAccountList {
    FfiAccountList(ptr: __swift_bridge__$ffi_fixture_accounts())
}
public func ffi_fixture_body() -> FfiBodyResult {
    FfiBodyResult(ptr: __swift_bridge__$ffi_fixture_body())
}
public func ffi_fixture_resumed_draft() -> FfiResumedDraft {
    FfiResumedDraft(ptr: __swift_bridge__$ffi_fixture_resumed_draft())
}
public func ffi_fixture_error_count() -> UInt32 {
    __swift_bridge__$ffi_fixture_error_count()
}
public func ffi_fixture_error(_ index: UInt32) throws -> () {
    try { let val = __swift_bridge__$ffi_fixture_error(index); switch val.tag { case __swift_bridge__$ResultVoidAndFfiError$ResultOk: return case __swift_bridge__$ResultVoidAndFfiError$ResultErr: throw val.payload.err.intoSwiftRepr() default: fatalError() } }()
}
public func ffi_fixture_echo_string<GenericIntoRustString: IntoRustString>(_ value: GenericIntoRustString) -> RustString {
    RustString(ptr: __swift_bridge__$ffi_fixture_echo_string({ let rustString = value.intoRustString(); rustString.isOwned = false; return rustString.ptr }()))
}
public func ffi_fixture_echo_bytes(_ value: RustVec<UInt8>) -> RustVec<UInt8> {
    RustVec(ptr: __swift_bridge__$ffi_fixture_echo_bytes({ let val = value; val.isOwned = false; return val.ptr }()))
}
public func ffi_fixture_echo_draft(_ value: FfiDraft) -> FfiDraft {
    __swift_bridge__$ffi_fixture_echo_draft(value.intoFfiRepr()).intoSwiftRepr()
}
public func ffi_fixture_echo_settings(_ value: FfiAccountSettings) -> FfiAccountSettings {
    __swift_bridge__$ffi_fixture_echo_settings(value.intoFfiRepr()).intoSwiftRepr()
}
public func ffi_fixture_echo_callback(_ value: FfiOAuthCallback) -> FfiOAuthCallback {
    __swift_bridge__$ffi_fixture_echo_callback(value.intoFfiRepr()).intoSwiftRepr()
}
public func ffi_fixture_echo_discarded(_ value: FfiDiscarded) -> FfiDiscarded {
    __swift_bridge__$ffi_fixture_echo_discarded(value.intoFfiRepr()).intoSwiftRepr()
}
public func ffi_fixture_echo_scope(_ value: FfiReplyScope) -> FfiReplyScope {
    __swift_bridge__$ffi_fixture_echo_scope(value.intoFfiRepr()).intoSwiftRepr()
}
public func ffi_fixture_async_panic() async throws -> UInt32 {
    func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultU32AndFfiError) {
        let wrapper = Unmanaged<CbWrapper$ffi_fixture_async_panic>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
        switch rustFnRetVal.tag { case __swift_bridge__$ResultU32AndFfiError$ResultOk: wrapper.cb(.success(rustFnRetVal.payload.ok)) case __swift_bridge__$ResultU32AndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
    }

    return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<UInt32, Error>) in
        let callback = { rustFnRetVal in
            continuation.resume(with: rustFnRetVal)
        }

        let wrapper = CbWrapper$ffi_fixture_async_panic(cb: callback)
        let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

        __swift_bridge__$ffi_fixture_async_panic(wrapperPtr, onComplete)
    })
}
class CbWrapper$ffi_fixture_async_panic {
    var cb: (Result<UInt32, Error>) -> ()

    public init(cb: @escaping (Result<UInt32, Error>) -> ()) {
        self.cb = cb
    }
}
public struct FfiFolder {
    public var name: RustString
    public var path: RustString
    public var unread_count: UInt32
    public var total_count: UInt32
    public var mailbox_id: RustString
    public var role: Optional<RustString>
    public var sort_order: UInt32
    public var parent_id: Optional<RustString>
    public var rights: UInt16

    public init(name: RustString,path: RustString,unread_count: UInt32,total_count: UInt32,mailbox_id: RustString,role: Optional<RustString>,sort_order: UInt32,parent_id: Optional<RustString>,rights: UInt16) {
        self.name = name
        self.path = path
        self.unread_count = unread_count
        self.total_count = total_count
        self.mailbox_id = mailbox_id
        self.role = role
        self.sort_order = sort_order
        self.parent_id = parent_id
        self.rights = rights
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiFolder {
        { let val = self; return __swift_bridge__$FfiFolder(name: { let rustString = val.name.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), path: { let rustString = val.path.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), unread_count: val.unread_count, total_count: val.total_count, mailbox_id: { let rustString = val.mailbox_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), role: { if let rustString = optionalStringIntoRustString(val.role) { rustString.isOwned = false; return rustString.ptr } else { return nil } }(), sort_order: val.sort_order, parent_id: { if let rustString = optionalStringIntoRustString(val.parent_id) { rustString.isOwned = false; return rustString.ptr } else { return nil } }(), rights: val.rights); }()
    }
}
extension __swift_bridge__$FfiFolder {
    @inline(__always)
    func intoSwiftRepr() -> FfiFolder {
        { let val = self; return FfiFolder(name: RustString(ptr: val.name), path: RustString(ptr: val.path), unread_count: val.unread_count, total_count: val.total_count, mailbox_id: RustString(ptr: val.mailbox_id), role: { let val = val.role; if val != nil { return RustString(ptr: val!) } else { return nil } }(), sort_order: val.sort_order, parent_id: { let val = val.parent_id; if val != nil { return RustString(ptr: val!) } else { return nil } }(), rights: val.rights); }()
    }
}
extension __swift_bridge__$Option$FfiFolder {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiFolder> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiFolder>) -> __swift_bridge__$Option$FfiFolder {
        if let v = val {
            return __swift_bridge__$Option$FfiFolder(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiFolder(is_some: false, val: __swift_bridge__$FfiFolder())
        }
    }
}
public struct FfiMessageSummary {
    public var email_id: RustString
    public var account_id: RustString
    public var subject: RustString
    public var from: RustString
    public var to: RustString
    public var cc: RustString
    public var date: RustString
    public var is_read: Bool
    public var is_starred: Bool
    public var has_attachments: Bool
    public var thread_id: Optional<RustString>
    public var mailbox_id: RustString
    public var timestamp: Int64
    public var message_id: RustString
    public var in_reply_to: Optional<RustString>
    public var reply_to: Optional<RustString>

    public init(email_id: RustString,account_id: RustString,subject: RustString,from: RustString,to: RustString,cc: RustString,date: RustString,is_read: Bool,is_starred: Bool,has_attachments: Bool,thread_id: Optional<RustString>,mailbox_id: RustString,timestamp: Int64,message_id: RustString,in_reply_to: Optional<RustString>,reply_to: Optional<RustString>) {
        self.email_id = email_id
        self.account_id = account_id
        self.subject = subject
        self.from = from
        self.to = to
        self.cc = cc
        self.date = date
        self.is_read = is_read
        self.is_starred = is_starred
        self.has_attachments = has_attachments
        self.thread_id = thread_id
        self.mailbox_id = mailbox_id
        self.timestamp = timestamp
        self.message_id = message_id
        self.in_reply_to = in_reply_to
        self.reply_to = reply_to
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiMessageSummary {
        { let val = self; return __swift_bridge__$FfiMessageSummary(email_id: { let rustString = val.email_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), account_id: { let rustString = val.account_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), subject: { let rustString = val.subject.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), from: { let rustString = val.from.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), to: { let rustString = val.to.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), cc: { let rustString = val.cc.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), date: { let rustString = val.date.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), is_read: val.is_read, is_starred: val.is_starred, has_attachments: val.has_attachments, thread_id: { if let rustString = optionalStringIntoRustString(val.thread_id) { rustString.isOwned = false; return rustString.ptr } else { return nil } }(), mailbox_id: { let rustString = val.mailbox_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), timestamp: val.timestamp, message_id: { let rustString = val.message_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), in_reply_to: { if let rustString = optionalStringIntoRustString(val.in_reply_to) { rustString.isOwned = false; return rustString.ptr } else { return nil } }(), reply_to: { if let rustString = optionalStringIntoRustString(val.reply_to) { rustString.isOwned = false; return rustString.ptr } else { return nil } }()); }()
    }
}
extension __swift_bridge__$FfiMessageSummary {
    @inline(__always)
    func intoSwiftRepr() -> FfiMessageSummary {
        { let val = self; return FfiMessageSummary(email_id: RustString(ptr: val.email_id), account_id: RustString(ptr: val.account_id), subject: RustString(ptr: val.subject), from: RustString(ptr: val.from), to: RustString(ptr: val.to), cc: RustString(ptr: val.cc), date: RustString(ptr: val.date), is_read: val.is_read, is_starred: val.is_starred, has_attachments: val.has_attachments, thread_id: { let val = val.thread_id; if val != nil { return RustString(ptr: val!) } else { return nil } }(), mailbox_id: RustString(ptr: val.mailbox_id), timestamp: val.timestamp, message_id: RustString(ptr: val.message_id), in_reply_to: { let val = val.in_reply_to; if val != nil { return RustString(ptr: val!) } else { return nil } }(), reply_to: { let val = val.reply_to; if val != nil { return RustString(ptr: val!) } else { return nil } }()); }()
    }
}
extension __swift_bridge__$Option$FfiMessageSummary {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiMessageSummary> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiMessageSummary>) -> __swift_bridge__$Option$FfiMessageSummary {
        if let v = val {
            return __swift_bridge__$Option$FfiMessageSummary(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiMessageSummary(is_some: false, val: __swift_bridge__$FfiMessageSummary())
        }
    }
}
public struct FfiThreadSummary {
    public var thread_id: RustString
    public var account_id: RustString
    public var mailbox_id: RustString
    public var message_count: UInt32
    public var unread_count: UInt32
    public var is_starred: Bool
    public var has_attachments: Bool
    public var participants: RustString

    public init(thread_id: RustString,account_id: RustString,mailbox_id: RustString,message_count: UInt32,unread_count: UInt32,is_starred: Bool,has_attachments: Bool,participants: RustString) {
        self.thread_id = thread_id
        self.account_id = account_id
        self.mailbox_id = mailbox_id
        self.message_count = message_count
        self.unread_count = unread_count
        self.is_starred = is_starred
        self.has_attachments = has_attachments
        self.participants = participants
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiThreadSummary {
        { let val = self; return __swift_bridge__$FfiThreadSummary(thread_id: { let rustString = val.thread_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), account_id: { let rustString = val.account_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), mailbox_id: { let rustString = val.mailbox_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), message_count: val.message_count, unread_count: val.unread_count, is_starred: val.is_starred, has_attachments: val.has_attachments, participants: { let rustString = val.participants.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); }()
    }
}
extension __swift_bridge__$FfiThreadSummary {
    @inline(__always)
    func intoSwiftRepr() -> FfiThreadSummary {
        { let val = self; return FfiThreadSummary(thread_id: RustString(ptr: val.thread_id), account_id: RustString(ptr: val.account_id), mailbox_id: RustString(ptr: val.mailbox_id), message_count: val.message_count, unread_count: val.unread_count, is_starred: val.is_starred, has_attachments: val.has_attachments, participants: RustString(ptr: val.participants)); }()
    }
}
extension __swift_bridge__$Option$FfiThreadSummary {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiThreadSummary> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiThreadSummary>) -> __swift_bridge__$Option$FfiThreadSummary {
        if let v = val {
            return __swift_bridge__$Option$FfiThreadSummary(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiThreadSummary(is_some: false, val: __swift_bridge__$FfiThreadSummary())
        }
    }
}
public struct FfiAttachmentInfo {
    public var filename: RustString
    public var mime_type: RustString
    public var data_size: UInt64
    public var is_image: Bool

    public init(filename: RustString,mime_type: RustString,data_size: UInt64,is_image: Bool) {
        self.filename = filename
        self.mime_type = mime_type
        self.data_size = data_size
        self.is_image = is_image
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiAttachmentInfo {
        { let val = self; return __swift_bridge__$FfiAttachmentInfo(filename: { let rustString = val.filename.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), mime_type: { let rustString = val.mime_type.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), data_size: val.data_size, is_image: val.is_image); }()
    }
}
extension __swift_bridge__$FfiAttachmentInfo {
    @inline(__always)
    func intoSwiftRepr() -> FfiAttachmentInfo {
        { let val = self; return FfiAttachmentInfo(filename: RustString(ptr: val.filename), mime_type: RustString(ptr: val.mime_type), data_size: val.data_size, is_image: val.is_image); }()
    }
}
extension __swift_bridge__$Option$FfiAttachmentInfo {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiAttachmentInfo> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiAttachmentInfo>) -> __swift_bridge__$Option$FfiAttachmentInfo {
        if let v = val {
            return __swift_bridge__$Option$FfiAttachmentInfo(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiAttachmentInfo(is_some: false, val: __swift_bridge__$FfiAttachmentInfo())
        }
    }
}
public struct FfiAccountInfo {
    public var id: RustString
    public var label: RustString
    public var jmap_url: RustString
    public var username: RustString
    public var email: RustString

    public init(id: RustString,label: RustString,jmap_url: RustString,username: RustString,email: RustString) {
        self.id = id
        self.label = label
        self.jmap_url = jmap_url
        self.username = username
        self.email = email
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiAccountInfo {
        { let val = self; return __swift_bridge__$FfiAccountInfo(id: { let rustString = val.id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), label: { let rustString = val.label.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), jmap_url: { let rustString = val.jmap_url.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), username: { let rustString = val.username.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), email: { let rustString = val.email.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); }()
    }
}
extension __swift_bridge__$FfiAccountInfo {
    @inline(__always)
    func intoSwiftRepr() -> FfiAccountInfo {
        { let val = self; return FfiAccountInfo(id: RustString(ptr: val.id), label: RustString(ptr: val.label), jmap_url: RustString(ptr: val.jmap_url), username: RustString(ptr: val.username), email: RustString(ptr: val.email)); }()
    }
}
extension __swift_bridge__$Option$FfiAccountInfo {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiAccountInfo> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiAccountInfo>) -> __swift_bridge__$Option$FfiAccountInfo {
        if let v = val {
            return __swift_bridge__$Option$FfiAccountInfo(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiAccountInfo(is_some: false, val: __swift_bridge__$FfiAccountInfo())
        }
    }
}
public enum FfiRespondsTo {
    case Nothing
    case Reply(email_id: RustString)
    case Forward(email_id: RustString)
}
extension FfiRespondsTo {
    func intoFfiRepr() -> __swift_bridge__$FfiRespondsTo {
        switch self {
            case FfiRespondsTo.Nothing:
                return {var val = __swift_bridge__$FfiRespondsTo(); val.tag = __swift_bridge__$FfiRespondsTo$Nothing; return val }()
            case FfiRespondsTo.Reply(let email_id):
                return __swift_bridge__$FfiRespondsTo(tag: __swift_bridge__$FfiRespondsTo$Reply, payload: __swift_bridge__$FfiRespondsToFields(Reply: __swift_bridge__$FfiRespondsTo$FieldOfReply(email_id: { let rustString = email_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }())))
            case FfiRespondsTo.Forward(let email_id):
                return __swift_bridge__$FfiRespondsTo(tag: __swift_bridge__$FfiRespondsTo$Forward, payload: __swift_bridge__$FfiRespondsToFields(Forward: __swift_bridge__$FfiRespondsTo$FieldOfForward(email_id: { let rustString = email_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }())))
        }
    }
}
extension __swift_bridge__$FfiRespondsTo {
    func intoSwiftRepr() -> FfiRespondsTo {
        switch self.tag {
            case __swift_bridge__$FfiRespondsTo$Nothing:
                return FfiRespondsTo.Nothing
            case __swift_bridge__$FfiRespondsTo$Reply:
                return FfiRespondsTo.Reply(email_id: RustString(ptr: self.payload.Reply.email_id))
            case __swift_bridge__$FfiRespondsTo$Forward:
                return FfiRespondsTo.Forward(email_id: RustString(ptr: self.payload.Forward.email_id))
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiRespondsTo {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiRespondsTo> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiRespondsTo>) -> __swift_bridge__$Option$FfiRespondsTo {
        if let v = val {
            return __swift_bridge__$Option$FfiRespondsTo(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiRespondsTo(is_some: false, val: __swift_bridge__$FfiRespondsTo())
        }
    }
}
public struct FfiDraft {
    public var draft_id: RustString
    public var from: RustString
    public var to: RustString
    public var cc: RustString
    public var bcc: RustString
    public var subject: RustString
    public var body: RustString
    public var in_reply_to: Optional<RustString>
    public var references: Optional<RustString>
    public var responds_to: FfiRespondsTo

    public init(draft_id: RustString,from: RustString,to: RustString,cc: RustString,bcc: RustString,subject: RustString,body: RustString,in_reply_to: Optional<RustString>,references: Optional<RustString>,responds_to: FfiRespondsTo) {
        self.draft_id = draft_id
        self.from = from
        self.to = to
        self.cc = cc
        self.bcc = bcc
        self.subject = subject
        self.body = body
        self.in_reply_to = in_reply_to
        self.references = references
        self.responds_to = responds_to
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiDraft {
        { let val = self; return __swift_bridge__$FfiDraft(draft_id: { let rustString = val.draft_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), from: { let rustString = val.from.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), to: { let rustString = val.to.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), cc: { let rustString = val.cc.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), bcc: { let rustString = val.bcc.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), subject: { let rustString = val.subject.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), body: { let rustString = val.body.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), in_reply_to: { if let rustString = optionalStringIntoRustString(val.in_reply_to) { rustString.isOwned = false; return rustString.ptr } else { return nil } }(), references: { if let rustString = optionalStringIntoRustString(val.references) { rustString.isOwned = false; return rustString.ptr } else { return nil } }(), responds_to: val.responds_to.intoFfiRepr()); }()
    }
}
extension __swift_bridge__$FfiDraft {
    @inline(__always)
    func intoSwiftRepr() -> FfiDraft {
        { let val = self; return FfiDraft(draft_id: RustString(ptr: val.draft_id), from: RustString(ptr: val.from), to: RustString(ptr: val.to), cc: RustString(ptr: val.cc), bcc: RustString(ptr: val.bcc), subject: RustString(ptr: val.subject), body: RustString(ptr: val.body), in_reply_to: { let val = val.in_reply_to; if val != nil { return RustString(ptr: val!) } else { return nil } }(), references: { let val = val.references; if val != nil { return RustString(ptr: val!) } else { return nil } }(), responds_to: val.responds_to.intoSwiftRepr()); }()
    }
}
extension __swift_bridge__$Option$FfiDraft {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiDraft> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiDraft>) -> __swift_bridge__$Option$FfiDraft {
        if let v = val {
            return __swift_bridge__$Option$FfiDraft(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiDraft(is_some: false, val: __swift_bridge__$FfiDraft())
        }
    }
}
public enum FfiDiscarded {
    case Everywhere
    case ServerCopyLeft(message: RustString)
}
extension FfiDiscarded {
    func intoFfiRepr() -> __swift_bridge__$FfiDiscarded {
        switch self {
            case FfiDiscarded.Everywhere:
                return {var val = __swift_bridge__$FfiDiscarded(); val.tag = __swift_bridge__$FfiDiscarded$Everywhere; return val }()
            case FfiDiscarded.ServerCopyLeft(let message):
                return __swift_bridge__$FfiDiscarded(tag: __swift_bridge__$FfiDiscarded$ServerCopyLeft, payload: __swift_bridge__$FfiDiscardedFields(ServerCopyLeft: __swift_bridge__$FfiDiscarded$FieldOfServerCopyLeft(message: { let rustString = message.intoRustString(); rustString.isOwned = false; return rustString.ptr }())))
        }
    }
}
extension __swift_bridge__$FfiDiscarded {
    func intoSwiftRepr() -> FfiDiscarded {
        switch self.tag {
            case __swift_bridge__$FfiDiscarded$Everywhere:
                return FfiDiscarded.Everywhere
            case __swift_bridge__$FfiDiscarded$ServerCopyLeft:
                return FfiDiscarded.ServerCopyLeft(message: RustString(ptr: self.payload.ServerCopyLeft.message))
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiDiscarded {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiDiscarded> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiDiscarded>) -> __swift_bridge__$Option$FfiDiscarded {
        if let v = val {
            return __swift_bridge__$Option$FfiDiscarded(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiDiscarded(is_some: false, val: __swift_bridge__$FfiDiscarded())
        }
    }
}
public enum FfiBackfillStep {
    case Extended
    case Done
}
extension FfiBackfillStep {
    func intoFfiRepr() -> __swift_bridge__$FfiBackfillStep {
        switch self {
            case FfiBackfillStep.Extended:
                return __swift_bridge__$FfiBackfillStep(tag: __swift_bridge__$FfiBackfillStep$Extended)
            case FfiBackfillStep.Done:
                return __swift_bridge__$FfiBackfillStep(tag: __swift_bridge__$FfiBackfillStep$Done)
        }
    }
}
extension __swift_bridge__$FfiBackfillStep {
    func intoSwiftRepr() -> FfiBackfillStep {
        switch self.tag {
            case __swift_bridge__$FfiBackfillStep$Extended:
                return FfiBackfillStep.Extended
            case __swift_bridge__$FfiBackfillStep$Done:
                return FfiBackfillStep.Done
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiBackfillStep {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiBackfillStep> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiBackfillStep>) -> __swift_bridge__$Option$FfiBackfillStep {
        if let v = val {
            return __swift_bridge__$Option$FfiBackfillStep(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiBackfillStep(is_some: false, val: __swift_bridge__$FfiBackfillStep())
        }
    }
}
extension FfiBackfillStep: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiBackfillStep$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiBackfillStep$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiBackfillStep$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiBackfillStep$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiBackfillStep$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiBackfillStep$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiBackfillStep$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiBackfillStep$len(vecPtr)
    }
}
public enum FfiAuthKind {
    case Token
    case OAuth
}
extension FfiAuthKind {
    func intoFfiRepr() -> __swift_bridge__$FfiAuthKind {
        switch self {
            case FfiAuthKind.Token:
                return __swift_bridge__$FfiAuthKind(tag: __swift_bridge__$FfiAuthKind$Token)
            case FfiAuthKind.OAuth:
                return __swift_bridge__$FfiAuthKind(tag: __swift_bridge__$FfiAuthKind$OAuth)
        }
    }
}
extension __swift_bridge__$FfiAuthKind {
    func intoSwiftRepr() -> FfiAuthKind {
        switch self.tag {
            case __swift_bridge__$FfiAuthKind$Token:
                return FfiAuthKind.Token
            case __swift_bridge__$FfiAuthKind$OAuth:
                return FfiAuthKind.OAuth
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiAuthKind {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiAuthKind> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiAuthKind>) -> __swift_bridge__$Option$FfiAuthKind {
        if let v = val {
            return __swift_bridge__$Option$FfiAuthKind(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiAuthKind(is_some: false, val: __swift_bridge__$FfiAuthKind())
        }
    }
}
extension FfiAuthKind: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiAuthKind$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiAuthKind$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiAuthKind$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiAuthKind$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiAuthKind$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiAuthKind$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiAuthKind$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiAuthKind$len(vecPtr)
    }
}
public enum FfiIssuerParameter {
    case Sent
    case NotAdvertised
}
extension FfiIssuerParameter {
    func intoFfiRepr() -> __swift_bridge__$FfiIssuerParameter {
        switch self {
            case FfiIssuerParameter.Sent:
                return __swift_bridge__$FfiIssuerParameter(tag: __swift_bridge__$FfiIssuerParameter$Sent)
            case FfiIssuerParameter.NotAdvertised:
                return __swift_bridge__$FfiIssuerParameter(tag: __swift_bridge__$FfiIssuerParameter$NotAdvertised)
        }
    }
}
extension __swift_bridge__$FfiIssuerParameter {
    func intoSwiftRepr() -> FfiIssuerParameter {
        switch self.tag {
            case __swift_bridge__$FfiIssuerParameter$Sent:
                return FfiIssuerParameter.Sent
            case __swift_bridge__$FfiIssuerParameter$NotAdvertised:
                return FfiIssuerParameter.NotAdvertised
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiIssuerParameter {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiIssuerParameter> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiIssuerParameter>) -> __swift_bridge__$Option$FfiIssuerParameter {
        if let v = val {
            return __swift_bridge__$Option$FfiIssuerParameter(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiIssuerParameter(is_some: false, val: __swift_bridge__$FfiIssuerParameter())
        }
    }
}
extension FfiIssuerParameter: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiIssuerParameter$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiIssuerParameter$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiIssuerParameter$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiIssuerParameter$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiIssuerParameter$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiIssuerParameter$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiIssuerParameter$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiIssuerParameter$len(vecPtr)
    }
}
public enum FfiReplyScope {
    case Sender
    case All
}
extension FfiReplyScope {
    func intoFfiRepr() -> __swift_bridge__$FfiReplyScope {
        switch self {
            case FfiReplyScope.Sender:
                return __swift_bridge__$FfiReplyScope(tag: __swift_bridge__$FfiReplyScope$Sender)
            case FfiReplyScope.All:
                return __swift_bridge__$FfiReplyScope(tag: __swift_bridge__$FfiReplyScope$All)
        }
    }
}
extension __swift_bridge__$FfiReplyScope {
    func intoSwiftRepr() -> FfiReplyScope {
        switch self.tag {
            case __swift_bridge__$FfiReplyScope$Sender:
                return FfiReplyScope.Sender
            case __swift_bridge__$FfiReplyScope$All:
                return FfiReplyScope.All
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiReplyScope {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiReplyScope> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiReplyScope>) -> __swift_bridge__$Option$FfiReplyScope {
        if let v = val {
            return __swift_bridge__$Option$FfiReplyScope(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiReplyScope(is_some: false, val: __swift_bridge__$FfiReplyScope())
        }
    }
}
extension FfiReplyScope: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiReplyScope$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiReplyScope$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiReplyScope$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiReplyScope$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiReplyScope$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiReplyScope$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiReplyScope$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiReplyScope$len(vecPtr)
    }
}
public struct FfiReplyRecipients {
    public var to: RustString
    public var cc: RustString

    public init(to: RustString,cc: RustString) {
        self.to = to
        self.cc = cc
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiReplyRecipients {
        { let val = self; return __swift_bridge__$FfiReplyRecipients(to: { let rustString = val.to.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), cc: { let rustString = val.cc.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); }()
    }
}
extension __swift_bridge__$FfiReplyRecipients {
    @inline(__always)
    func intoSwiftRepr() -> FfiReplyRecipients {
        { let val = self; return FfiReplyRecipients(to: RustString(ptr: val.to), cc: RustString(ptr: val.cc)); }()
    }
}
extension __swift_bridge__$Option$FfiReplyRecipients {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiReplyRecipients> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiReplyRecipients>) -> __swift_bridge__$Option$FfiReplyRecipients {
        if let v = val {
            return __swift_bridge__$Option$FfiReplyRecipients(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiReplyRecipients(is_some: false, val: __swift_bridge__$FfiReplyRecipients())
        }
    }
}
public enum FfiHistorySyncMode {
    case Off
    case On
}
extension FfiHistorySyncMode {
    func intoFfiRepr() -> __swift_bridge__$FfiHistorySyncMode {
        switch self {
            case FfiHistorySyncMode.Off:
                return __swift_bridge__$FfiHistorySyncMode(tag: __swift_bridge__$FfiHistorySyncMode$Off)
            case FfiHistorySyncMode.On:
                return __swift_bridge__$FfiHistorySyncMode(tag: __swift_bridge__$FfiHistorySyncMode$On)
        }
    }
}
extension __swift_bridge__$FfiHistorySyncMode {
    func intoSwiftRepr() -> FfiHistorySyncMode {
        switch self.tag {
            case __swift_bridge__$FfiHistorySyncMode$Off:
                return FfiHistorySyncMode.Off
            case __swift_bridge__$FfiHistorySyncMode$On:
                return FfiHistorySyncMode.On
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiHistorySyncMode {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiHistorySyncMode> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiHistorySyncMode>) -> __swift_bridge__$Option$FfiHistorySyncMode {
        if let v = val {
            return __swift_bridge__$Option$FfiHistorySyncMode(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiHistorySyncMode(is_some: false, val: __swift_bridge__$FfiHistorySyncMode())
        }
    }
}
extension FfiHistorySyncMode: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiHistorySyncMode$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiHistorySyncMode$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiHistorySyncMode$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiHistorySyncMode$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiHistorySyncMode$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiHistorySyncMode$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiHistorySyncMode$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiHistorySyncMode$len(vecPtr)
    }
}
public struct FfiOAuthReauthInfo {
    public var account_id: RustString
    public var username: RustString
    public var jmap_url: RustString
    public var issuer: RustString
    public var client_id: RustString
    public var resource: RustString
    public var token_endpoint: RustString

    public init(account_id: RustString,username: RustString,jmap_url: RustString,issuer: RustString,client_id: RustString,resource: RustString,token_endpoint: RustString) {
        self.account_id = account_id
        self.username = username
        self.jmap_url = jmap_url
        self.issuer = issuer
        self.client_id = client_id
        self.resource = resource
        self.token_endpoint = token_endpoint
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiOAuthReauthInfo {
        { let val = self; return __swift_bridge__$FfiOAuthReauthInfo(account_id: { let rustString = val.account_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), username: { let rustString = val.username.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), jmap_url: { let rustString = val.jmap_url.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), issuer: { let rustString = val.issuer.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), client_id: { let rustString = val.client_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), resource: { let rustString = val.resource.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), token_endpoint: { let rustString = val.token_endpoint.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); }()
    }
}
extension __swift_bridge__$FfiOAuthReauthInfo {
    @inline(__always)
    func intoSwiftRepr() -> FfiOAuthReauthInfo {
        { let val = self; return FfiOAuthReauthInfo(account_id: RustString(ptr: val.account_id), username: RustString(ptr: val.username), jmap_url: RustString(ptr: val.jmap_url), issuer: RustString(ptr: val.issuer), client_id: RustString(ptr: val.client_id), resource: RustString(ptr: val.resource), token_endpoint: RustString(ptr: val.token_endpoint)); }()
    }
}
extension __swift_bridge__$Option$FfiOAuthReauthInfo {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiOAuthReauthInfo> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiOAuthReauthInfo>) -> __swift_bridge__$Option$FfiOAuthReauthInfo {
        if let v = val {
            return __swift_bridge__$Option$FfiOAuthReauthInfo(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiOAuthReauthInfo(is_some: false, val: __swift_bridge__$FfiOAuthReauthInfo())
        }
    }
}
public struct FfiAccountSettings {
    public var id: RustString
    public var label: RustString
    public var jmap_url: RustString
    public var username: RustString
    public var email_addresses: RustString
    public var auth: FfiAuthKind
    public var history_sync: FfiHistorySyncMode
    public var max_per_mailbox: Optional<UInt32>

    public init(id: RustString,label: RustString,jmap_url: RustString,username: RustString,email_addresses: RustString,auth: FfiAuthKind,history_sync: FfiHistorySyncMode,max_per_mailbox: Optional<UInt32>) {
        self.id = id
        self.label = label
        self.jmap_url = jmap_url
        self.username = username
        self.email_addresses = email_addresses
        self.auth = auth
        self.history_sync = history_sync
        self.max_per_mailbox = max_per_mailbox
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiAccountSettings {
        { let val = self; return __swift_bridge__$FfiAccountSettings(id: { let rustString = val.id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), label: { let rustString = val.label.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), jmap_url: { let rustString = val.jmap_url.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), username: { let rustString = val.username.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), email_addresses: { let rustString = val.email_addresses.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), auth: val.auth.intoFfiRepr(), history_sync: val.history_sync.intoFfiRepr(), max_per_mailbox: val.max_per_mailbox.intoFfiRepr()); }()
    }
}
extension __swift_bridge__$FfiAccountSettings {
    @inline(__always)
    func intoSwiftRepr() -> FfiAccountSettings {
        { let val = self; return FfiAccountSettings(id: RustString(ptr: val.id), label: RustString(ptr: val.label), jmap_url: RustString(ptr: val.jmap_url), username: RustString(ptr: val.username), email_addresses: RustString(ptr: val.email_addresses), auth: val.auth.intoSwiftRepr(), history_sync: val.history_sync.intoSwiftRepr(), max_per_mailbox: val.max_per_mailbox.intoSwiftRepr()); }()
    }
}
extension __swift_bridge__$Option$FfiAccountSettings {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiAccountSettings> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiAccountSettings>) -> __swift_bridge__$Option$FfiAccountSettings {
        if let v = val {
            return __swift_bridge__$Option$FfiAccountSettings(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiAccountSettings(is_some: false, val: __swift_bridge__$FfiAccountSettings())
        }
    }
}
public struct FfiOAuthStartResult {
    public var auth_url: RustString
    public var state: RustString
    public var client_id: RustString
    public var token_endpoint: RustString
    public var issuer: RustString
    public var issuer_parameter: FfiIssuerParameter
    public var resource: RustString
    public var pkce_verifier: RustString
    public var optional_scope: RustString

    public init(auth_url: RustString,state: RustString,client_id: RustString,token_endpoint: RustString,issuer: RustString,issuer_parameter: FfiIssuerParameter,resource: RustString,pkce_verifier: RustString,optional_scope: RustString) {
        self.auth_url = auth_url
        self.state = state
        self.client_id = client_id
        self.token_endpoint = token_endpoint
        self.issuer = issuer
        self.issuer_parameter = issuer_parameter
        self.resource = resource
        self.pkce_verifier = pkce_verifier
        self.optional_scope = optional_scope
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiOAuthStartResult {
        { let val = self; return __swift_bridge__$FfiOAuthStartResult(auth_url: { let rustString = val.auth_url.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), state: { let rustString = val.state.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), client_id: { let rustString = val.client_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), token_endpoint: { let rustString = val.token_endpoint.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), issuer: { let rustString = val.issuer.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), issuer_parameter: val.issuer_parameter.intoFfiRepr(), resource: { let rustString = val.resource.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), pkce_verifier: { let rustString = val.pkce_verifier.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), optional_scope: { let rustString = val.optional_scope.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); }()
    }
}
extension __swift_bridge__$FfiOAuthStartResult {
    @inline(__always)
    func intoSwiftRepr() -> FfiOAuthStartResult {
        { let val = self; return FfiOAuthStartResult(auth_url: RustString(ptr: val.auth_url), state: RustString(ptr: val.state), client_id: RustString(ptr: val.client_id), token_endpoint: RustString(ptr: val.token_endpoint), issuer: RustString(ptr: val.issuer), issuer_parameter: val.issuer_parameter.intoSwiftRepr(), resource: RustString(ptr: val.resource), pkce_verifier: RustString(ptr: val.pkce_verifier), optional_scope: RustString(ptr: val.optional_scope)); }()
    }
}
extension __swift_bridge__$Option$FfiOAuthStartResult {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiOAuthStartResult> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiOAuthStartResult>) -> __swift_bridge__$Option$FfiOAuthStartResult {
        if let v = val {
            return __swift_bridge__$Option$FfiOAuthStartResult(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiOAuthStartResult(is_some: false, val: __swift_bridge__$FfiOAuthStartResult())
        }
    }
}
public struct FfiOAuthCallback {
    public var callback_url: RustString
    public var redirect_uri: RustString
    public var state: RustString
    public var issuer: RustString
    public var issuer_parameter: FfiIssuerParameter
    public var token_endpoint: RustString
    public var client_id: RustString
    public var resource: RustString
    public var pkce_verifier: RustString
    public var optional_scope: RustString

    public init(callback_url: RustString,redirect_uri: RustString,state: RustString,issuer: RustString,issuer_parameter: FfiIssuerParameter,token_endpoint: RustString,client_id: RustString,resource: RustString,pkce_verifier: RustString,optional_scope: RustString) {
        self.callback_url = callback_url
        self.redirect_uri = redirect_uri
        self.state = state
        self.issuer = issuer
        self.issuer_parameter = issuer_parameter
        self.token_endpoint = token_endpoint
        self.client_id = client_id
        self.resource = resource
        self.pkce_verifier = pkce_verifier
        self.optional_scope = optional_scope
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiOAuthCallback {
        { let val = self; return __swift_bridge__$FfiOAuthCallback(callback_url: { let rustString = val.callback_url.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), redirect_uri: { let rustString = val.redirect_uri.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), state: { let rustString = val.state.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), issuer: { let rustString = val.issuer.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), issuer_parameter: val.issuer_parameter.intoFfiRepr(), token_endpoint: { let rustString = val.token_endpoint.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), client_id: { let rustString = val.client_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), resource: { let rustString = val.resource.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), pkce_verifier: { let rustString = val.pkce_verifier.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), optional_scope: { let rustString = val.optional_scope.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); }()
    }
}
extension __swift_bridge__$FfiOAuthCallback {
    @inline(__always)
    func intoSwiftRepr() -> FfiOAuthCallback {
        { let val = self; return FfiOAuthCallback(callback_url: RustString(ptr: val.callback_url), redirect_uri: RustString(ptr: val.redirect_uri), state: RustString(ptr: val.state), issuer: RustString(ptr: val.issuer), issuer_parameter: val.issuer_parameter.intoSwiftRepr(), token_endpoint: RustString(ptr: val.token_endpoint), client_id: RustString(ptr: val.client_id), resource: RustString(ptr: val.resource), pkce_verifier: RustString(ptr: val.pkce_verifier), optional_scope: RustString(ptr: val.optional_scope)); }()
    }
}
extension __swift_bridge__$Option$FfiOAuthCallback {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiOAuthCallback> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiOAuthCallback>) -> __swift_bridge__$Option$FfiOAuthCallback {
        if let v = val {
            return __swift_bridge__$Option$FfiOAuthCallback(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiOAuthCallback(is_some: false, val: __swift_bridge__$FfiOAuthCallback())
        }
    }
}
public struct FfiTokenResult {
    public var access_token: RustString
    public var refresh_token: RustString
    public var scope: RustString

    public init(access_token: RustString,refresh_token: RustString,scope: RustString) {
        self.access_token = access_token
        self.refresh_token = refresh_token
        self.scope = scope
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiTokenResult {
        { let val = self; return __swift_bridge__$FfiTokenResult(access_token: { let rustString = val.access_token.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), refresh_token: { let rustString = val.refresh_token.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), scope: { let rustString = val.scope.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); }()
    }
}
extension __swift_bridge__$FfiTokenResult {
    @inline(__always)
    func intoSwiftRepr() -> FfiTokenResult {
        { let val = self; return FfiTokenResult(access_token: RustString(ptr: val.access_token), refresh_token: RustString(ptr: val.refresh_token), scope: RustString(ptr: val.scope)); }()
    }
}
extension __swift_bridge__$Option$FfiTokenResult {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiTokenResult> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiTokenResult>) -> __swift_bridge__$Option$FfiTokenResult {
        if let v = val {
            return __swift_bridge__$Option$FfiTokenResult(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiTokenResult(is_some: false, val: __swift_bridge__$FfiTokenResult())
        }
    }
}
public enum FfiError {
    case NeedsSetup
    case TokenNeeded(account_id: RustString, username: RustString, jmap_url: RustString)
    case OAuthReauth(account_id: RustString)
    case Reconnect(message: RustString)
    case RetryLater(message: RustString)
    case Resync(message: RustString)
    case Failed(message: RustString)
    case NeedsCredentials(message: RustString)
    case ConfirmMailbox(account_id: RustString, confirmation_id: RustString, question: RustString)
}
extension FfiError {
    func intoFfiRepr() -> __swift_bridge__$FfiError {
        switch self {
            case FfiError.NeedsSetup:
                return {var val = __swift_bridge__$FfiError(); val.tag = __swift_bridge__$FfiError$NeedsSetup; return val }()
            case FfiError.TokenNeeded(let account_id, let username, let jmap_url):
                return __swift_bridge__$FfiError(tag: __swift_bridge__$FfiError$TokenNeeded, payload: __swift_bridge__$FfiErrorFields(TokenNeeded: __swift_bridge__$FfiError$FieldOfTokenNeeded(account_id: { let rustString = account_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), username: { let rustString = username.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), jmap_url: { let rustString = jmap_url.intoRustString(); rustString.isOwned = false; return rustString.ptr }())))
            case FfiError.OAuthReauth(let account_id):
                return __swift_bridge__$FfiError(tag: __swift_bridge__$FfiError$OAuthReauth, payload: __swift_bridge__$FfiErrorFields(OAuthReauth: __swift_bridge__$FfiError$FieldOfOAuthReauth(account_id: { let rustString = account_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }())))
            case FfiError.Reconnect(let message):
                return __swift_bridge__$FfiError(tag: __swift_bridge__$FfiError$Reconnect, payload: __swift_bridge__$FfiErrorFields(Reconnect: __swift_bridge__$FfiError$FieldOfReconnect(message: { let rustString = message.intoRustString(); rustString.isOwned = false; return rustString.ptr }())))
            case FfiError.RetryLater(let message):
                return __swift_bridge__$FfiError(tag: __swift_bridge__$FfiError$RetryLater, payload: __swift_bridge__$FfiErrorFields(RetryLater: __swift_bridge__$FfiError$FieldOfRetryLater(message: { let rustString = message.intoRustString(); rustString.isOwned = false; return rustString.ptr }())))
            case FfiError.Resync(let message):
                return __swift_bridge__$FfiError(tag: __swift_bridge__$FfiError$Resync, payload: __swift_bridge__$FfiErrorFields(Resync: __swift_bridge__$FfiError$FieldOfResync(message: { let rustString = message.intoRustString(); rustString.isOwned = false; return rustString.ptr }())))
            case FfiError.Failed(let message):
                return __swift_bridge__$FfiError(tag: __swift_bridge__$FfiError$Failed, payload: __swift_bridge__$FfiErrorFields(Failed: __swift_bridge__$FfiError$FieldOfFailed(message: { let rustString = message.intoRustString(); rustString.isOwned = false; return rustString.ptr }())))
            case FfiError.NeedsCredentials(let message):
                return __swift_bridge__$FfiError(tag: __swift_bridge__$FfiError$NeedsCredentials, payload: __swift_bridge__$FfiErrorFields(NeedsCredentials: __swift_bridge__$FfiError$FieldOfNeedsCredentials(message: { let rustString = message.intoRustString(); rustString.isOwned = false; return rustString.ptr }())))
            case FfiError.ConfirmMailbox(let account_id, let confirmation_id, let question):
                return __swift_bridge__$FfiError(tag: __swift_bridge__$FfiError$ConfirmMailbox, payload: __swift_bridge__$FfiErrorFields(ConfirmMailbox: __swift_bridge__$FfiError$FieldOfConfirmMailbox(account_id: { let rustString = account_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), confirmation_id: { let rustString = confirmation_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), question: { let rustString = question.intoRustString(); rustString.isOwned = false; return rustString.ptr }())))
        }
    }
}
extension __swift_bridge__$FfiError {
    func intoSwiftRepr() -> FfiError {
        switch self.tag {
            case __swift_bridge__$FfiError$NeedsSetup:
                return FfiError.NeedsSetup
            case __swift_bridge__$FfiError$TokenNeeded:
                return FfiError.TokenNeeded(account_id: RustString(ptr: self.payload.TokenNeeded.account_id), username: RustString(ptr: self.payload.TokenNeeded.username), jmap_url: RustString(ptr: self.payload.TokenNeeded.jmap_url))
            case __swift_bridge__$FfiError$OAuthReauth:
                return FfiError.OAuthReauth(account_id: RustString(ptr: self.payload.OAuthReauth.account_id))
            case __swift_bridge__$FfiError$Reconnect:
                return FfiError.Reconnect(message: RustString(ptr: self.payload.Reconnect.message))
            case __swift_bridge__$FfiError$RetryLater:
                return FfiError.RetryLater(message: RustString(ptr: self.payload.RetryLater.message))
            case __swift_bridge__$FfiError$Resync:
                return FfiError.Resync(message: RustString(ptr: self.payload.Resync.message))
            case __swift_bridge__$FfiError$Failed:
                return FfiError.Failed(message: RustString(ptr: self.payload.Failed.message))
            case __swift_bridge__$FfiError$NeedsCredentials:
                return FfiError.NeedsCredentials(message: RustString(ptr: self.payload.NeedsCredentials.message))
            case __swift_bridge__$FfiError$ConfirmMailbox:
                return FfiError.ConfirmMailbox(account_id: RustString(ptr: self.payload.ConfirmMailbox.account_id), confirmation_id: RustString(ptr: self.payload.ConfirmMailbox.confirmation_id), question: RustString(ptr: self.payload.ConfirmMailbox.question))
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiError {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiError> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiError>) -> __swift_bridge__$Option$FfiError {
        if let v = val {
            return __swift_bridge__$Option$FfiError(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiError(is_some: false, val: __swift_bridge__$FfiError())
        }
    }
}

public class FfiJmapSession: FfiJmapSessionRefMut {
    var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$FfiJmapSession$_free(ptr)
        }
    }
}
public class FfiJmapSessionRefMut: FfiJmapSessionRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class FfiJmapSessionRef {
    var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension FfiJmapSessionRef {
    public func fetch_folders() async throws -> FfiFolderList {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiFolderListAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$fetch_folders>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiFolderListAndFfiError$ResultOk: wrapper.cb(.success(FfiFolderList(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiFolderListAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiFolderList, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$fetch_folders(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$fetch_folders(wrapperPtr, onComplete, ptr)
        })
    }
    class CbWrapper$FfiJmapSession$fetch_folders {
        var cb: (Result<FfiFolderList, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiFolderList, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func sync_email_changes() async throws -> () {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultVoidAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$sync_email_changes>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultVoidAndFfiError$ResultOk: wrapper.cb(.success(())) case __swift_bridge__$ResultVoidAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<(), Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$sync_email_changes(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$sync_email_changes(wrapperPtr, onComplete, ptr)
        })
    }
    class CbWrapper$FfiJmapSession$sync_email_changes {
        var cb: (Result<(), Error>) -> ()
    
        public init(cb: @escaping (Result<(), Error>) -> ()) {
            self.cb = cb
        }
    }

    public func threads_first_page<GenericIntoRustString: IntoRustString>(_ mailbox_id: GenericIntoRustString, _ limit: UInt32) async throws -> FfiThreadList {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiThreadListAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$threads_first_page>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiThreadListAndFfiError$ResultOk: wrapper.cb(.success(FfiThreadList(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiThreadListAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiThreadList, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$threads_first_page(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$threads_first_page(wrapperPtr, onComplete, ptr, { let rustString = mailbox_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), limit)
        })
    }
    class CbWrapper$FfiJmapSession$threads_first_page {
        var cb: (Result<FfiThreadList, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiThreadList, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func threads_page_after<GenericIntoRustString: IntoRustString>(_ mailbox_id: GenericIntoRustString, _ after_timestamp: Int64, _ after_thread_id: GenericIntoRustString) async throws -> FfiThreadList {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiThreadListAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$threads_page_after>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiThreadListAndFfiError$ResultOk: wrapper.cb(.success(FfiThreadList(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiThreadListAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiThreadList, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$threads_page_after(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$threads_page_after(wrapperPtr, onComplete, ptr, { let rustString = mailbox_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), after_timestamp, { let rustString = after_thread_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
        })
    }
    class CbWrapper$FfiJmapSession$threads_page_after {
        var cb: (Result<FfiThreadList, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiThreadList, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func cached_threads<GenericIntoRustString: IntoRustString>(_ mailbox_id: GenericIntoRustString, _ limit: UInt32) async throws -> FfiThreadList {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiThreadListAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$cached_threads>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiThreadListAndFfiError$ResultOk: wrapper.cb(.success(FfiThreadList(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiThreadListAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiThreadList, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$cached_threads(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$cached_threads(wrapperPtr, onComplete, ptr, { let rustString = mailbox_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), limit)
        })
    }
    class CbWrapper$FfiJmapSession$cached_threads {
        var cb: (Result<FfiThreadList, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiThreadList, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func cached_conversation<GenericIntoRustString: IntoRustString>(_ thread_id: GenericIntoRustString, _ mailbox_id: GenericIntoRustString) async throws -> FfiMessageList {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiMessageListAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$cached_conversation>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiMessageListAndFfiError$ResultOk: wrapper.cb(.success(FfiMessageList(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiMessageListAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiMessageList, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$cached_conversation(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$cached_conversation(wrapperPtr, onComplete, ptr, { let rustString = thread_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = mailbox_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
        })
    }
    class CbWrapper$FfiJmapSession$cached_conversation {
        var cb: (Result<FfiMessageList, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiMessageList, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func load_conversation<GenericIntoRustString: IntoRustString>(_ thread_id: GenericIntoRustString, _ mailbox_id: GenericIntoRustString) async throws -> FfiMessageList {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiMessageListAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$load_conversation>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiMessageListAndFfiError$ResultOk: wrapper.cb(.success(FfiMessageList(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiMessageListAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiMessageList, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$load_conversation(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$load_conversation(wrapperPtr, onComplete, ptr, { let rustString = thread_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = mailbox_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
        })
    }
    class CbWrapper$FfiJmapSession$load_conversation {
        var cb: (Result<FfiMessageList, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiMessageList, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func fetch_body<GenericIntoRustString: IntoRustString>(_ email_id: GenericIntoRustString) async throws -> FfiBodyResult {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiBodyResultAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$fetch_body>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiBodyResultAndFfiError$ResultOk: wrapper.cb(.success(FfiBodyResult(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiBodyResultAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiBodyResult, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$fetch_body(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$fetch_body(wrapperPtr, onComplete, ptr, { let rustString = email_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
        })
    }
    class CbWrapper$FfiJmapSession$fetch_body {
        var cb: (Result<FfiBodyResult, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiBodyResult, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func load_cached_folders() async throws -> FfiFolderList {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiFolderListAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$load_cached_folders>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiFolderListAndFfiError$ResultOk: wrapper.cb(.success(FfiFolderList(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiFolderListAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiFolderList, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$load_cached_folders(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$load_cached_folders(wrapperPtr, onComplete, ptr)
        })
    }
    class CbWrapper$FfiJmapSession$load_cached_folders {
        var cb: (Result<FfiFolderList, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiFolderList, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func set_thread_flag<GenericIntoRustString: IntoRustString>(_ mailbox_id: GenericIntoRustString, _ thread_id: GenericIntoRustString, _ latest_email_id: GenericIntoRustString, _ flag: GenericIntoRustString, _ value: Bool) async throws -> () {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultVoidAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$set_thread_flag>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultVoidAndFfiError$ResultOk: wrapper.cb(.success(())) case __swift_bridge__$ResultVoidAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<(), Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$set_thread_flag(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$set_thread_flag(wrapperPtr, onComplete, ptr, { let rustString = mailbox_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = thread_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = latest_email_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = flag.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), value)
        })
    }
    class CbWrapper$FfiJmapSession$set_thread_flag {
        var cb: (Result<(), Error>) -> ()
    
        public init(cb: @escaping (Result<(), Error>) -> ()) {
            self.cb = cb
        }
    }

    public func move_thread<GenericIntoRustString: IntoRustString>(_ mailbox_id: GenericIntoRustString, _ thread_id: GenericIntoRustString, _ latest_email_id: GenericIntoRustString, _ dest_mailbox_id: GenericIntoRustString) async throws -> () {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultVoidAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$move_thread>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultVoidAndFfiError$ResultOk: wrapper.cb(.success(())) case __swift_bridge__$ResultVoidAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<(), Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$move_thread(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$move_thread(wrapperPtr, onComplete, ptr, { let rustString = mailbox_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = thread_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = latest_email_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = dest_mailbox_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
        })
    }
    class CbWrapper$FfiJmapSession$move_thread {
        var cb: (Result<(), Error>) -> ()
    
        public init(cb: @escaping (Result<(), Error>) -> ()) {
            self.cb = cb
        }
    }

    public func sender_address() -> RustString {
        RustString(ptr: __swift_bridge__$FfiJmapSession$sender_address(ptr))
    }

    public func sender_choices() -> RustVec<RustString> {
        RustVec(ptr: __swift_bridge__$FfiJmapSession$sender_choices(ptr))
    }

    public func ordered_senders() async throws -> FfiSenders {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiSendersAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$ordered_senders>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiSendersAndFfiError$ResultOk: wrapper.cb(.success(FfiSenders(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiSendersAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiSenders, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$ordered_senders(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$ordered_senders(wrapperPtr, onComplete, ptr)
        })
    }
    class CbWrapper$FfiJmapSession$ordered_senders {
        var cb: (Result<FfiSenders, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiSenders, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func reply_sender<GenericIntoRustString: IntoRustString>(_ recipients: GenericIntoRustString) -> RustString {
        RustString(ptr: __swift_bridge__$FfiJmapSession$reply_sender(ptr, { let rustString = recipients.intoRustString(); rustString.isOwned = false; return rustString.ptr }()))
    }

    public func reply_recipients<GenericIntoRustString: IntoRustString>(_ from: GenericIntoRustString, _ to: GenericIntoRustString, _ cc: GenericIntoRustString, _ reply_to: GenericIntoRustString, _ scope: FfiReplyScope) -> FfiReplyRecipients {
        __swift_bridge__$FfiJmapSession$reply_recipients(ptr, { let rustString = from.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = to.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = cc.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = reply_to.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), scope.intoFfiRepr()).intoSwiftRepr()
    }

    public func save_draft(_ draft: FfiDraft) async throws -> () {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultVoidAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$save_draft>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultVoidAndFfiError$ResultOk: wrapper.cb(.success(())) case __swift_bridge__$ResultVoidAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<(), Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$save_draft(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$save_draft(wrapperPtr, onComplete, ptr, draft.intoFfiRepr())
        })
    }
    class CbWrapper$FfiJmapSession$save_draft {
        var cb: (Result<(), Error>) -> ()
    
        public init(cb: @escaping (Result<(), Error>) -> ()) {
            self.cb = cb
        }
    }

    public func attachment_refusal<GenericIntoRustString: IntoRustString>(_ attached_bytes: UInt64, _ filename: GenericIntoRustString, _ size: UInt64) -> Optional<RustString> {
        { let val = __swift_bridge__$FfiJmapSession$attachment_refusal(ptr, attached_bytes, { let rustString = filename.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), size); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }

    public func set_draft_attachments<GenericIntoRustString: IntoRustString>(_ draft_id: GenericIntoRustString, _ attachments: FfiOutgoingAttachmentsRef) async throws -> () {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultVoidAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$set_draft_attachments>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultVoidAndFfiError$ResultOk: wrapper.cb(.success(())) case __swift_bridge__$ResultVoidAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<(), Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$set_draft_attachments(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$set_draft_attachments(wrapperPtr, onComplete, ptr, { let rustString = draft_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), attachments.ptr)
        })
    }
    class CbWrapper$FfiJmapSession$set_draft_attachments {
        var cb: (Result<(), Error>) -> ()
    
        public init(cb: @escaping (Result<(), Error>) -> ()) {
            self.cb = cb
        }
    }

    public func push_draft<GenericIntoRustString: IntoRustString>(_ draft_id: GenericIntoRustString) async throws -> RustString {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultStringAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$push_draft>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultStringAndFfiError$ResultOk: wrapper.cb(.success(RustString(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultStringAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<RustString, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$push_draft(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$push_draft(wrapperPtr, onComplete, ptr, { let rustString = draft_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
        })
    }
    class CbWrapper$FfiJmapSession$push_draft {
        var cb: (Result<RustString, Error>) -> ()
    
        public init(cb: @escaping (Result<RustString, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func push_pending_drafts() async throws -> UInt32 {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultU32AndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$push_pending_drafts>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultU32AndFfiError$ResultOk: wrapper.cb(.success(rustFnRetVal.payload.ok)) case __swift_bridge__$ResultU32AndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<UInt32, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$push_pending_drafts(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$push_pending_drafts(wrapperPtr, onComplete, ptr)
        })
    }
    class CbWrapper$FfiJmapSession$push_pending_drafts {
        var cb: (Result<UInt32, Error>) -> ()
    
        public init(cb: @escaping (Result<UInt32, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func load_draft<GenericIntoRustString: IntoRustString>(_ draft_id: GenericIntoRustString) async throws -> FfiResumedDraft {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiResumedDraftAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$load_draft>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiResumedDraftAndFfiError$ResultOk: wrapper.cb(.success(FfiResumedDraft(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiResumedDraftAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiResumedDraft, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$load_draft(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$load_draft(wrapperPtr, onComplete, ptr, { let rustString = draft_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
        })
    }
    class CbWrapper$FfiJmapSession$load_draft {
        var cb: (Result<FfiResumedDraft, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiResumedDraft, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func discard_draft<GenericIntoRustString: IntoRustString>(_ draft_id: GenericIntoRustString) async throws -> FfiDiscarded {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiDiscardedAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$discard_draft>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiDiscardedAndFfiError$ResultOk: wrapper.cb(.success(rustFnRetVal.payload.ok.intoSwiftRepr())) case __swift_bridge__$ResultFfiDiscardedAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiDiscarded, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$discard_draft(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$discard_draft(wrapperPtr, onComplete, ptr, { let rustString = draft_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
        })
    }
    class CbWrapper$FfiJmapSession$discard_draft {
        var cb: (Result<FfiDiscarded, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiDiscarded, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func resume_draft<GenericIntoRustString: IntoRustString>(_ email_id: GenericIntoRustString) async throws -> FfiResumedDraft {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiResumedDraftAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$resume_draft>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiResumedDraftAndFfiError$ResultOk: wrapper.cb(.success(FfiResumedDraft(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiResumedDraftAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiResumedDraft, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$resume_draft(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$resume_draft(wrapperPtr, onComplete, ptr, { let rustString = email_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
        })
    }
    class CbWrapper$FfiJmapSession$resume_draft {
        var cb: (Result<FfiResumedDraft, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiResumedDraft, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func history_sync_folders() async throws -> FfiFolderList {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiFolderListAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$history_sync_folders>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiFolderListAndFfiError$ResultOk: wrapper.cb(.success(FfiFolderList(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiFolderListAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiFolderList, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$history_sync_folders(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$history_sync_folders(wrapperPtr, onComplete, ptr)
        })
    }
    class CbWrapper$FfiJmapSession$history_sync_folders {
        var cb: (Result<FfiFolderList, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiFolderList, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func backfill_batch<GenericIntoRustString: IntoRustString>(_ mailbox_id: GenericIntoRustString) async throws -> FfiBackfillStep {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiBackfillStepAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$backfill_batch>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiBackfillStepAndFfiError$ResultOk: wrapper.cb(.success(rustFnRetVal.payload.ok.intoSwiftRepr())) case __swift_bridge__$ResultFfiBackfillStepAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiBackfillStep, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$backfill_batch(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$backfill_batch(wrapperPtr, onComplete, ptr, { let rustString = mailbox_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
        })
    }
    class CbWrapper$FfiJmapSession$backfill_batch {
        var cb: (Result<FfiBackfillStep, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiBackfillStep, Error>) -> ()) {
            self.cb = cb
        }
    }
}
extension FfiJmapSession: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiJmapSession$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiJmapSession$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: FfiJmapSession) {
        __swift_bridge__$Vec_FfiJmapSession$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_FfiJmapSession$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (FfiJmapSession(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiJmapSessionRef> {
        let pointer = __swift_bridge__$Vec_FfiJmapSession$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiJmapSessionRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiJmapSessionRefMut> {
        let pointer = __swift_bridge__$Vec_FfiJmapSession$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiJmapSessionRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<FfiJmapSessionRef> {
        UnsafePointer<FfiJmapSessionRef>(OpaquePointer(__swift_bridge__$Vec_FfiJmapSession$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiJmapSession$len(vecPtr)
    }
}


public class FfiOutgoingAttachments: FfiOutgoingAttachmentsRefMut {
    var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$FfiOutgoingAttachments$_free(ptr)
        }
    }
}
public class FfiOutgoingAttachmentsRefMut: FfiOutgoingAttachmentsRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
extension FfiOutgoingAttachmentsRefMut {
    public func add<GenericIntoRustString: IntoRustString>(_ filename: GenericIntoRustString, _ mime_type: GenericIntoRustString, _ data: RustVec<UInt8>) {
        __swift_bridge__$FfiOutgoingAttachments$add(ptr, { let rustString = filename.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = mime_type.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let val = data; val.isOwned = false; return val.ptr }())
    }
}
public class FfiOutgoingAttachmentsRef {
    var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension FfiOutgoingAttachmentsRef {
    public func count() -> UInt {
        __swift_bridge__$FfiOutgoingAttachments$count(ptr)
    }
}
extension FfiOutgoingAttachments: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiOutgoingAttachments$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiOutgoingAttachments$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: FfiOutgoingAttachments) {
        __swift_bridge__$Vec_FfiOutgoingAttachments$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_FfiOutgoingAttachments$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (FfiOutgoingAttachments(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiOutgoingAttachmentsRef> {
        let pointer = __swift_bridge__$Vec_FfiOutgoingAttachments$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiOutgoingAttachmentsRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiOutgoingAttachmentsRefMut> {
        let pointer = __swift_bridge__$Vec_FfiOutgoingAttachments$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiOutgoingAttachmentsRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<FfiOutgoingAttachmentsRef> {
        UnsafePointer<FfiOutgoingAttachmentsRef>(OpaquePointer(__swift_bridge__$Vec_FfiOutgoingAttachments$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiOutgoingAttachments$len(vecPtr)
    }
}


public class FfiSenders: FfiSendersRefMut {
    var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$FfiSenders$_free(ptr)
        }
    }
}
public class FfiSendersRefMut: FfiSendersRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class FfiSendersRef {
    var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension FfiSendersRef {
    public func sender_count() -> UInt {
        __swift_bridge__$FfiSenders$sender_count(ptr)
    }

    public func sender_at(_ index: UInt) -> Optional<RustString> {
        { let val = __swift_bridge__$FfiSenders$sender_at(ptr, index); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }
}
extension FfiSenders: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiSenders$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiSenders$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: FfiSenders) {
        __swift_bridge__$Vec_FfiSenders$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_FfiSenders$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (FfiSenders(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiSendersRef> {
        let pointer = __swift_bridge__$Vec_FfiSenders$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiSendersRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiSendersRefMut> {
        let pointer = __swift_bridge__$Vec_FfiSenders$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiSendersRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<FfiSendersRef> {
        UnsafePointer<FfiSendersRef>(OpaquePointer(__swift_bridge__$Vec_FfiSenders$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiSenders$len(vecPtr)
    }
}


public class FfiFolderList: FfiFolderListRefMut {
    var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$FfiFolderList$_free(ptr)
        }
    }
}
public class FfiFolderListRefMut: FfiFolderListRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class FfiFolderListRef {
    var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension FfiFolderListRef {
    public func folder_count() -> UInt {
        __swift_bridge__$FfiFolderList$folder_count(ptr)
    }

    public func folder_at(_ index: UInt) -> Optional<FfiFolder> {
        __swift_bridge__$FfiFolderList$folder_at(ptr, index).intoSwiftRepr()
    }
}
extension FfiFolderList: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiFolderList$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiFolderList$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: FfiFolderList) {
        __swift_bridge__$Vec_FfiFolderList$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_FfiFolderList$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (FfiFolderList(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiFolderListRef> {
        let pointer = __swift_bridge__$Vec_FfiFolderList$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiFolderListRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiFolderListRefMut> {
        let pointer = __swift_bridge__$Vec_FfiFolderList$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiFolderListRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<FfiFolderListRef> {
        UnsafePointer<FfiFolderListRef>(OpaquePointer(__swift_bridge__$Vec_FfiFolderList$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiFolderList$len(vecPtr)
    }
}


public class FfiMessageList: FfiMessageListRefMut {
    var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$FfiMessageList$_free(ptr)
        }
    }
}
public class FfiMessageListRefMut: FfiMessageListRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class FfiMessageListRef {
    var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension FfiMessageListRef {
    public func message_count() -> UInt {
        __swift_bridge__$FfiMessageList$message_count(ptr)
    }

    public func message_at(_ index: UInt) -> Optional<FfiMessageSummary> {
        __swift_bridge__$FfiMessageList$message_at(ptr, index).intoSwiftRepr()
    }
}
extension FfiMessageList: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiMessageList$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiMessageList$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: FfiMessageList) {
        __swift_bridge__$Vec_FfiMessageList$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_FfiMessageList$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (FfiMessageList(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiMessageListRef> {
        let pointer = __swift_bridge__$Vec_FfiMessageList$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiMessageListRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiMessageListRefMut> {
        let pointer = __swift_bridge__$Vec_FfiMessageList$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiMessageListRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<FfiMessageListRef> {
        UnsafePointer<FfiMessageListRef>(OpaquePointer(__swift_bridge__$Vec_FfiMessageList$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiMessageList$len(vecPtr)
    }
}


public class FfiThreadList: FfiThreadListRefMut {
    var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$FfiThreadList$_free(ptr)
        }
    }
}
public class FfiThreadListRefMut: FfiThreadListRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class FfiThreadListRef {
    var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension FfiThreadListRef {
    public func thread_count() -> UInt {
        __swift_bridge__$FfiThreadList$thread_count(ptr)
    }

    public func thread_at(_ index: UInt) -> Optional<FfiThreadSummary> {
        __swift_bridge__$FfiThreadList$thread_at(ptr, index).intoSwiftRepr()
    }

    public func latest_at(_ index: UInt) -> Optional<FfiMessageSummary> {
        __swift_bridge__$FfiThreadList$latest_at(ptr, index).intoSwiftRepr()
    }

    public func has_more() -> Bool {
        __swift_bridge__$FfiThreadList$has_more(ptr)
    }
}
extension FfiThreadList: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiThreadList$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiThreadList$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: FfiThreadList) {
        __swift_bridge__$Vec_FfiThreadList$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_FfiThreadList$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (FfiThreadList(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiThreadListRef> {
        let pointer = __swift_bridge__$Vec_FfiThreadList$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiThreadListRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiThreadListRefMut> {
        let pointer = __swift_bridge__$Vec_FfiThreadList$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiThreadListRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<FfiThreadListRef> {
        UnsafePointer<FfiThreadListRef>(OpaquePointer(__swift_bridge__$Vec_FfiThreadList$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiThreadList$len(vecPtr)
    }
}


public class FfiAccountSettingsList: FfiAccountSettingsListRefMut {
    var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$FfiAccountSettingsList$_free(ptr)
        }
    }
}
public class FfiAccountSettingsListRefMut: FfiAccountSettingsListRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class FfiAccountSettingsListRef {
    var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension FfiAccountSettingsListRef {
    public func settings_count() -> UInt {
        __swift_bridge__$FfiAccountSettingsList$settings_count(ptr)
    }

    public func settings_at(_ index: UInt) -> Optional<FfiAccountSettings> {
        __swift_bridge__$FfiAccountSettingsList$settings_at(ptr, index).intoSwiftRepr()
    }
}
extension FfiAccountSettingsList: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiAccountSettingsList$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiAccountSettingsList$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: FfiAccountSettingsList) {
        __swift_bridge__$Vec_FfiAccountSettingsList$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_FfiAccountSettingsList$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (FfiAccountSettingsList(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiAccountSettingsListRef> {
        let pointer = __swift_bridge__$Vec_FfiAccountSettingsList$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiAccountSettingsListRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiAccountSettingsListRefMut> {
        let pointer = __swift_bridge__$Vec_FfiAccountSettingsList$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiAccountSettingsListRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<FfiAccountSettingsListRef> {
        UnsafePointer<FfiAccountSettingsListRef>(OpaquePointer(__swift_bridge__$Vec_FfiAccountSettingsList$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiAccountSettingsList$len(vecPtr)
    }
}


public class FfiAccountList: FfiAccountListRefMut {
    var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$FfiAccountList$_free(ptr)
        }
    }
}
public class FfiAccountListRefMut: FfiAccountListRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class FfiAccountListRef {
    var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension FfiAccountListRef {
    public func account_count() -> UInt {
        __swift_bridge__$FfiAccountList$account_count(ptr)
    }

    public func account_at(_ index: UInt) -> Optional<FfiAccountInfo> {
        __swift_bridge__$FfiAccountList$account_at(ptr, index).intoSwiftRepr()
    }
}
extension FfiAccountList: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiAccountList$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiAccountList$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: FfiAccountList) {
        __swift_bridge__$Vec_FfiAccountList$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_FfiAccountList$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (FfiAccountList(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiAccountListRef> {
        let pointer = __swift_bridge__$Vec_FfiAccountList$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiAccountListRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiAccountListRefMut> {
        let pointer = __swift_bridge__$Vec_FfiAccountList$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiAccountListRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<FfiAccountListRef> {
        UnsafePointer<FfiAccountListRef>(OpaquePointer(__swift_bridge__$Vec_FfiAccountList$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiAccountList$len(vecPtr)
    }
}


public class FfiResumedDraft: FfiResumedDraftRefMut {
    var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$FfiResumedDraft$_free(ptr)
        }
    }
}
public class FfiResumedDraftRefMut: FfiResumedDraftRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class FfiResumedDraftRef {
    var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension FfiResumedDraftRef {
    public func draft() -> FfiDraft {
        __swift_bridge__$FfiResumedDraft$draft(ptr).intoSwiftRepr()
    }

    public func attachment_count() -> UInt {
        __swift_bridge__$FfiResumedDraft$attachment_count(ptr)
    }

    public func attachment_info_at(_ index: UInt) -> Optional<FfiAttachmentInfo> {
        __swift_bridge__$FfiResumedDraft$attachment_info_at(ptr, index).intoSwiftRepr()
    }

    public func attachment_bytes_at(_ index: UInt) -> RustVec<UInt8> {
        RustVec(ptr: __swift_bridge__$FfiResumedDraft$attachment_bytes_at(ptr, index))
    }
}
extension FfiResumedDraft: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiResumedDraft$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiResumedDraft$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: FfiResumedDraft) {
        __swift_bridge__$Vec_FfiResumedDraft$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_FfiResumedDraft$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (FfiResumedDraft(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiResumedDraftRef> {
        let pointer = __swift_bridge__$Vec_FfiResumedDraft$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiResumedDraftRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiResumedDraftRefMut> {
        let pointer = __swift_bridge__$Vec_FfiResumedDraft$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiResumedDraftRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<FfiResumedDraftRef> {
        UnsafePointer<FfiResumedDraftRef>(OpaquePointer(__swift_bridge__$Vec_FfiResumedDraft$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiResumedDraft$len(vecPtr)
    }
}


public class FfiBodyResult: FfiBodyResultRefMut {
    var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$FfiBodyResult$_free(ptr)
        }
    }
}
public class FfiBodyResultRefMut: FfiBodyResultRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class FfiBodyResultRef {
    var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension FfiBodyResultRef {
    public func body_markdown() -> RustStr {
        __swift_bridge__$FfiBodyResult$body_markdown(ptr)
    }

    public func body_plain() -> RustStr {
        __swift_bridge__$FfiBodyResult$body_plain(ptr)
    }

    public func attachment_count() -> UInt {
        __swift_bridge__$FfiBodyResult$attachment_count(ptr)
    }

    public func attachment_info_at(_ index: UInt) -> Optional<FfiAttachmentInfo> {
        __swift_bridge__$FfiBodyResult$attachment_info_at(ptr, index).intoSwiftRepr()
    }

    public func attachment_bytes_at(_ index: UInt) -> RustVec<UInt8> {
        RustVec(ptr: __swift_bridge__$FfiBodyResult$attachment_bytes_at(ptr, index))
    }
}
extension FfiBodyResult: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiBodyResult$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiBodyResult$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: FfiBodyResult) {
        __swift_bridge__$Vec_FfiBodyResult$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_FfiBodyResult$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (FfiBodyResult(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiBodyResultRef> {
        let pointer = __swift_bridge__$Vec_FfiBodyResult$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiBodyResultRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiBodyResultRefMut> {
        let pointer = __swift_bridge__$Vec_FfiBodyResult$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiBodyResultRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<FfiBodyResultRef> {
        UnsafePointer<FfiBodyResultRef>(OpaquePointer(__swift_bridge__$Vec_FfiBodyResult$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiBodyResult$len(vecPtr)
    }
}



public func ffi_contact_typing<GenericIntoRustString: IntoRustString>(_ field: GenericIntoRustString) -> RustString {
    RustString(ptr: __swift_bridge__$ffi_contact_typing({ let rustString = field.intoRustString(); rustString.isOwned = false; return rustString.ptr }()))
}
public func ffi_contact_complete<GenericIntoRustString: IntoRustString>(_ field: GenericIntoRustString, _ contact: FfiContact) -> RustString {
    RustString(ptr: __swift_bridge__$ffi_contact_complete({ let rustString = field.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), contact.intoFfiRepr()))
}
public func ffi_contact_recipient(_ contact: FfiContact) -> RustString {
    RustString(ptr: __swift_bridge__$ffi_contact_recipient(contact.intoFfiRepr()))
}
public func ffi_contact_matches<GenericIntoRustString: IntoRustString>(_ contact: FfiContact, _ typed: GenericIntoRustString) -> Bool {
    __swift_bridge__$ffi_contact_matches(contact.intoFfiRepr(), { let rustString = typed.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
}
public func ffi_fixture_contacts() -> FfiContactList {
    FfiContactList(ptr: __swift_bridge__$ffi_fixture_contacts())
}
public enum FfiContactsSync {
    case NotOffered
    case Synced
}
extension FfiContactsSync {
    func intoFfiRepr() -> __swift_bridge__$FfiContactsSync {
        switch self {
            case FfiContactsSync.NotOffered:
                return __swift_bridge__$FfiContactsSync(tag: __swift_bridge__$FfiContactsSync$NotOffered)
            case FfiContactsSync.Synced:
                return __swift_bridge__$FfiContactsSync(tag: __swift_bridge__$FfiContactsSync$Synced)
        }
    }
}
extension __swift_bridge__$FfiContactsSync {
    func intoSwiftRepr() -> FfiContactsSync {
        switch self.tag {
            case __swift_bridge__$FfiContactsSync$NotOffered:
                return FfiContactsSync.NotOffered
            case __swift_bridge__$FfiContactsSync$Synced:
                return FfiContactsSync.Synced
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiContactsSync {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiContactsSync> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiContactsSync>) -> __swift_bridge__$Option$FfiContactsSync {
        if let v = val {
            return __swift_bridge__$Option$FfiContactsSync(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiContactsSync(is_some: false, val: __swift_bridge__$FfiContactsSync())
        }
    }
}
extension FfiContactsSync: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiContactsSync$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiContactsSync$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiContactsSync$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiContactsSync$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiContactsSync$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiContactsSync$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiContactsSync$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiContactsSync$len(vecPtr)
    }
}
public struct FfiContact {
    public var name: RustString
    public var email: RustString

    public init(name: RustString,email: RustString) {
        self.name = name
        self.email = email
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiContact {
        { let val = self; return __swift_bridge__$FfiContact(name: { let rustString = val.name.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), email: { let rustString = val.email.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); }()
    }
}
extension __swift_bridge__$FfiContact {
    @inline(__always)
    func intoSwiftRepr() -> FfiContact {
        { let val = self; return FfiContact(name: RustString(ptr: val.name), email: RustString(ptr: val.email)); }()
    }
}
extension __swift_bridge__$Option$FfiContact {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiContact> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiContact>) -> __swift_bridge__$Option$FfiContact {
        if let v = val {
            return __swift_bridge__$Option$FfiContact(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiContact(is_some: false, val: __swift_bridge__$FfiContact())
        }
    }
}


extension FfiJmapSessionRef {
    public func contacts_offered() -> Bool {
        __swift_bridge__$FfiJmapSession$contacts_offered(ptr)
    }

    public func sync_contacts() async throws -> FfiContactsSync {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiContactsSyncAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$sync_contacts>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiContactsSyncAndFfiError$ResultOk: wrapper.cb(.success(rustFnRetVal.payload.ok.intoSwiftRepr())) case __swift_bridge__$ResultFfiContactsSyncAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiContactsSync, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$sync_contacts(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$sync_contacts(wrapperPtr, onComplete, ptr)
        })
    }
    class CbWrapper$FfiJmapSession$sync_contacts {
        var cb: (Result<FfiContactsSync, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiContactsSync, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func suggest_contacts<GenericIntoRustString: IntoRustString>(_ typed: GenericIntoRustString) async throws -> FfiContactList {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiContactListAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$suggest_contacts>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiContactListAndFfiError$ResultOk: wrapper.cb(.success(FfiContactList(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiContactListAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiContactList, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$suggest_contacts(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$suggest_contacts(wrapperPtr, onComplete, ptr, { let rustString = typed.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
        })
    }
    class CbWrapper$FfiJmapSession$suggest_contacts {
        var cb: (Result<FfiContactList, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiContactList, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func contacts() async throws -> FfiContactList {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiContactListAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$contacts>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiContactListAndFfiError$ResultOk: wrapper.cb(.success(FfiContactList(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiContactListAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiContactList, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$contacts(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$contacts(wrapperPtr, onComplete, ptr)
        })
    }
    class CbWrapper$FfiJmapSession$contacts {
        var cb: (Result<FfiContactList, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiContactList, Error>) -> ()) {
            self.cb = cb
        }
    }
}

public class FfiContactList: FfiContactListRefMut {
    var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$FfiContactList$_free(ptr)
        }
    }
}
public class FfiContactListRefMut: FfiContactListRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class FfiContactListRef {
    var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension FfiContactListRef {
    public func contact_count() -> UInt {
        __swift_bridge__$FfiContactList$contact_count(ptr)
    }

    public func contact_at(_ index: UInt) -> Optional<FfiContact> {
        __swift_bridge__$FfiContactList$contact_at(ptr, index).intoSwiftRepr()
    }
}
extension FfiContactList: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiContactList$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiContactList$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: FfiContactList) {
        __swift_bridge__$Vec_FfiContactList$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_FfiContactList$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (FfiContactList(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiContactListRef> {
        let pointer = __swift_bridge__$Vec_FfiContactList$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiContactListRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiContactListRefMut> {
        let pointer = __swift_bridge__$Vec_FfiContactList$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiContactListRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<FfiContactListRef> {
        UnsafePointer<FfiContactListRef>(OpaquePointer(__swift_bridge__$Vec_FfiContactList$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiContactList$len(vecPtr)
    }
}



public func ffi_subfolder_refusal<GenericIntoRustString: IntoRustString>(_ rights: UInt16, _ folder: GenericIntoRustString) -> Optional<RustString> {
    { let val = __swift_bridge__$ffi_subfolder_refusal(rights, { let rustString = folder.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val != nil { return RustString(ptr: val!) } else { return nil } }()
}
public func ffi_rename_refusal<GenericIntoRustString: IntoRustString>(_ rights: UInt16, _ folder: GenericIntoRustString, _ role: Optional<GenericIntoRustString>) -> Optional<RustString> {
    { let val = __swift_bridge__$ffi_rename_refusal(rights, { let rustString = folder.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { if let rustString = optionalStringIntoRustString(role) { rustString.isOwned = false; return rustString.ptr } else { return nil } }()); if val != nil { return RustString(ptr: val!) } else { return nil } }()
}
public func ffi_delete_folder_refusal<GenericIntoRustString: IntoRustString>(_ rights: UInt16, _ folder: GenericIntoRustString, _ role: Optional<GenericIntoRustString>) -> Optional<RustString> {
    { let val = __swift_bridge__$ffi_delete_folder_refusal(rights, { let rustString = folder.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { if let rustString = optionalStringIntoRustString(role) { rustString.isOwned = false; return rustString.ptr } else { return nil } }()); if val != nil { return RustString(ptr: val!) } else { return nil } }()
}
public struct FfiFolderChange {
    public var mailbox_id: RustString

    public init(mailbox_id: RustString) {
        self.mailbox_id = mailbox_id
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiFolderChange {
        { let val = self; return __swift_bridge__$FfiFolderChange(mailbox_id: { let rustString = val.mailbox_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); }()
    }
}
extension __swift_bridge__$FfiFolderChange {
    @inline(__always)
    func intoSwiftRepr() -> FfiFolderChange {
        { let val = self; return FfiFolderChange(mailbox_id: RustString(ptr: val.mailbox_id)); }()
    }
}
extension __swift_bridge__$Option$FfiFolderChange {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiFolderChange> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiFolderChange>) -> __swift_bridge__$Option$FfiFolderChange {
        if let v = val {
            return __swift_bridge__$Option$FfiFolderChange(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiFolderChange(is_some: false, val: __swift_bridge__$FfiFolderChange())
        }
    }
}


extension FfiJmapSessionRef {
    public func create_folder<GenericIntoRustString: IntoRustString>(_ name: GenericIntoRustString, _ parent_id: Optional<GenericIntoRustString>) async throws -> FfiFolderChange {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiFolderChangeAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$create_folder>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiFolderChangeAndFfiError$ResultOk: wrapper.cb(.success(rustFnRetVal.payload.ok.intoSwiftRepr())) case __swift_bridge__$ResultFfiFolderChangeAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiFolderChange, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$create_folder(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$create_folder(wrapperPtr, onComplete, ptr, { let rustString = name.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { if let rustString = optionalStringIntoRustString(parent_id) { rustString.isOwned = false; return rustString.ptr } else { return nil } }())
        })
    }
    class CbWrapper$FfiJmapSession$create_folder {
        var cb: (Result<FfiFolderChange, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiFolderChange, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func rename_folder<GenericIntoRustString: IntoRustString>(_ mailbox_id: GenericIntoRustString, _ name: GenericIntoRustString) async throws -> FfiFolderChange {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiFolderChangeAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$rename_folder>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiFolderChangeAndFfiError$ResultOk: wrapper.cb(.success(rustFnRetVal.payload.ok.intoSwiftRepr())) case __swift_bridge__$ResultFfiFolderChangeAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiFolderChange, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$rename_folder(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$rename_folder(wrapperPtr, onComplete, ptr, { let rustString = mailbox_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = name.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
        })
    }
    class CbWrapper$FfiJmapSession$rename_folder {
        var cb: (Result<FfiFolderChange, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiFolderChange, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func delete_folder<GenericIntoRustString: IntoRustString>(_ mailbox_id: GenericIntoRustString) async throws -> FfiFolderChange {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiFolderChangeAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$delete_folder>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiFolderChangeAndFfiError$ResultOk: wrapper.cb(.success(rustFnRetVal.payload.ok.intoSwiftRepr())) case __swift_bridge__$ResultFfiFolderChangeAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiFolderChange, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$delete_folder(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$delete_folder(wrapperPtr, onComplete, ptr, { let rustString = mailbox_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
        })
    }
    class CbWrapper$FfiJmapSession$delete_folder {
        var cb: (Result<FfiFolderChange, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiFolderChange, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func top_level_folder_refusal() -> Optional<RustString> {
        { let val = __swift_bridge__$FfiJmapSession$top_level_folder_refusal(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }
}


public func ffi_parse_mailto<GenericIntoRustString: IntoRustString>(_ link: GenericIntoRustString) -> FfiMailto {
    __swift_bridge__$ffi_parse_mailto({ let rustString = link.intoRustString(); rustString.isOwned = false; return rustString.ptr }()).intoSwiftRepr()
}
public enum FfiMailto {
    case Compose(to: RustString, cc: RustString, bcc: RustString, subject: RustString, body: RustString, notice: RustString)
    case Refused(why: RustString)
}
extension FfiMailto {
    func intoFfiRepr() -> __swift_bridge__$FfiMailto {
        switch self {
            case FfiMailto.Compose(let to, let cc, let bcc, let subject, let body, let notice):
                return __swift_bridge__$FfiMailto(tag: __swift_bridge__$FfiMailto$Compose, payload: __swift_bridge__$FfiMailtoFields(Compose: __swift_bridge__$FfiMailto$FieldOfCompose(to: { let rustString = to.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), cc: { let rustString = cc.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), bcc: { let rustString = bcc.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), subject: { let rustString = subject.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), body: { let rustString = body.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), notice: { let rustString = notice.intoRustString(); rustString.isOwned = false; return rustString.ptr }())))
            case FfiMailto.Refused(let why):
                return __swift_bridge__$FfiMailto(tag: __swift_bridge__$FfiMailto$Refused, payload: __swift_bridge__$FfiMailtoFields(Refused: __swift_bridge__$FfiMailto$FieldOfRefused(why: { let rustString = why.intoRustString(); rustString.isOwned = false; return rustString.ptr }())))
        }
    }
}
extension __swift_bridge__$FfiMailto {
    func intoSwiftRepr() -> FfiMailto {
        switch self.tag {
            case __swift_bridge__$FfiMailto$Compose:
                return FfiMailto.Compose(to: RustString(ptr: self.payload.Compose.to), cc: RustString(ptr: self.payload.Compose.cc), bcc: RustString(ptr: self.payload.Compose.bcc), subject: RustString(ptr: self.payload.Compose.subject), body: RustString(ptr: self.payload.Compose.body), notice: RustString(ptr: self.payload.Compose.notice))
            case __swift_bridge__$FfiMailto$Refused:
                return FfiMailto.Refused(why: RustString(ptr: self.payload.Refused.why))
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiMailto {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiMailto> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiMailto>) -> __swift_bridge__$Option$FfiMailto {
        if let v = val {
            return __swift_bridge__$Option$FfiMailto(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiMailto(is_some: false, val: __swift_bridge__$FfiMailto())
        }
    }
}


public func ffi_recipients<GenericIntoRustString: IntoRustString>(_ to: GenericIntoRustString, _ cc: GenericIntoRustString) -> RustVec<RustString> {
    RustVec(ptr: __swift_bridge__$ffi_recipients({ let rustString = to.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = cc.intoRustString(); rustString.isOwned = false; return rustString.ptr }()))
}
public func ffi_fixture_masked_emails() -> FfiMaskedList {
    FfiMaskedList(ptr: __swift_bridge__$ffi_fixture_masked_emails())
}
public func ffi_fixture_masked_purpose() -> FfiMaskedPurpose {
    __swift_bridge__$ffi_fixture_masked_purpose().intoSwiftRepr()
}
public enum FfiMaskedState {
    case Pending
    case Enabled
    case Disabled
    case Deleted
}
extension FfiMaskedState {
    func intoFfiRepr() -> __swift_bridge__$FfiMaskedState {
        switch self {
            case FfiMaskedState.Pending:
                return __swift_bridge__$FfiMaskedState(tag: __swift_bridge__$FfiMaskedState$Pending)
            case FfiMaskedState.Enabled:
                return __swift_bridge__$FfiMaskedState(tag: __swift_bridge__$FfiMaskedState$Enabled)
            case FfiMaskedState.Disabled:
                return __swift_bridge__$FfiMaskedState(tag: __swift_bridge__$FfiMaskedState$Disabled)
            case FfiMaskedState.Deleted:
                return __swift_bridge__$FfiMaskedState(tag: __swift_bridge__$FfiMaskedState$Deleted)
        }
    }
}
extension __swift_bridge__$FfiMaskedState {
    func intoSwiftRepr() -> FfiMaskedState {
        switch self.tag {
            case __swift_bridge__$FfiMaskedState$Pending:
                return FfiMaskedState.Pending
            case __swift_bridge__$FfiMaskedState$Enabled:
                return FfiMaskedState.Enabled
            case __swift_bridge__$FfiMaskedState$Disabled:
                return FfiMaskedState.Disabled
            case __swift_bridge__$FfiMaskedState$Deleted:
                return FfiMaskedState.Deleted
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiMaskedState {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiMaskedState> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiMaskedState>) -> __swift_bridge__$Option$FfiMaskedState {
        if let v = val {
            return __swift_bridge__$Option$FfiMaskedState(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiMaskedState(is_some: false, val: __swift_bridge__$FfiMaskedState())
        }
    }
}
extension FfiMaskedState: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiMaskedState$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiMaskedState$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiMaskedState$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiMaskedState$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiMaskedState$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiMaskedState$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiMaskedState$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiMaskedState$len(vecPtr)
    }
}
public enum FfiMaskedAccess {
    case Offered
    case SignInAgain
    case NotOffered
}
extension FfiMaskedAccess {
    func intoFfiRepr() -> __swift_bridge__$FfiMaskedAccess {
        switch self {
            case FfiMaskedAccess.Offered:
                return __swift_bridge__$FfiMaskedAccess(tag: __swift_bridge__$FfiMaskedAccess$Offered)
            case FfiMaskedAccess.SignInAgain:
                return __swift_bridge__$FfiMaskedAccess(tag: __swift_bridge__$FfiMaskedAccess$SignInAgain)
            case FfiMaskedAccess.NotOffered:
                return __swift_bridge__$FfiMaskedAccess(tag: __swift_bridge__$FfiMaskedAccess$NotOffered)
        }
    }
}
extension __swift_bridge__$FfiMaskedAccess {
    func intoSwiftRepr() -> FfiMaskedAccess {
        switch self.tag {
            case __swift_bridge__$FfiMaskedAccess$Offered:
                return FfiMaskedAccess.Offered
            case __swift_bridge__$FfiMaskedAccess$SignInAgain:
                return FfiMaskedAccess.SignInAgain
            case __swift_bridge__$FfiMaskedAccess$NotOffered:
                return FfiMaskedAccess.NotOffered
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiMaskedAccess {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiMaskedAccess> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiMaskedAccess>) -> __swift_bridge__$Option$FfiMaskedAccess {
        if let v = val {
            return __swift_bridge__$Option$FfiMaskedAccess(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiMaskedAccess(is_some: false, val: __swift_bridge__$FfiMaskedAccess())
        }
    }
}
extension FfiMaskedAccess: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiMaskedAccess$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiMaskedAccess$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiMaskedAccess$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiMaskedAccess$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiMaskedAccess$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiMaskedAccess$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiMaskedAccess$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiMaskedAccess$len(vecPtr)
    }
}
public struct FfiMaskedEmail {
    public var id: RustString
    public var email: RustString
    public var state: FfiMaskedState
    public var site: Optional<RustString>
    public var description: RustString
    public var typed_site: RustString

    public init(id: RustString,email: RustString,state: FfiMaskedState,site: Optional<RustString>,description: RustString,typed_site: RustString) {
        self.id = id
        self.email = email
        self.state = state
        self.site = site
        self.description = description
        self.typed_site = typed_site
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiMaskedEmail {
        { let val = self; return __swift_bridge__$FfiMaskedEmail(id: { let rustString = val.id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), email: { let rustString = val.email.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), state: val.state.intoFfiRepr(), site: { if let rustString = optionalStringIntoRustString(val.site) { rustString.isOwned = false; return rustString.ptr } else { return nil } }(), description: { let rustString = val.description.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), typed_site: { let rustString = val.typed_site.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); }()
    }
}
extension __swift_bridge__$FfiMaskedEmail {
    @inline(__always)
    func intoSwiftRepr() -> FfiMaskedEmail {
        { let val = self; return FfiMaskedEmail(id: RustString(ptr: val.id), email: RustString(ptr: val.email), state: val.state.intoSwiftRepr(), site: { let val = val.site; if val != nil { return RustString(ptr: val!) } else { return nil } }(), description: RustString(ptr: val.description), typed_site: RustString(ptr: val.typed_site)); }()
    }
}
extension __swift_bridge__$Option$FfiMaskedEmail {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiMaskedEmail> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiMaskedEmail>) -> __swift_bridge__$Option$FfiMaskedEmail {
        if let v = val {
            return __swift_bridge__$Option$FfiMaskedEmail(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiMaskedEmail(is_some: false, val: __swift_bridge__$FfiMaskedEmail())
        }
    }
}
public struct FfiMaskedPurpose {
    public var site: Optional<RustString>
    public var typed_site: RustString
    public var description: RustString

    public init(site: Optional<RustString>,typed_site: RustString,description: RustString) {
        self.site = site
        self.typed_site = typed_site
        self.description = description
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiMaskedPurpose {
        { let val = self; return __swift_bridge__$FfiMaskedPurpose(site: { if let rustString = optionalStringIntoRustString(val.site) { rustString.isOwned = false; return rustString.ptr } else { return nil } }(), typed_site: { let rustString = val.typed_site.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), description: { let rustString = val.description.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); }()
    }
}
extension __swift_bridge__$FfiMaskedPurpose {
    @inline(__always)
    func intoSwiftRepr() -> FfiMaskedPurpose {
        { let val = self; return FfiMaskedPurpose(site: { let val = val.site; if val != nil { return RustString(ptr: val!) } else { return nil } }(), typed_site: RustString(ptr: val.typed_site), description: RustString(ptr: val.description)); }()
    }
}
extension __swift_bridge__$Option$FfiMaskedPurpose {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiMaskedPurpose> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiMaskedPurpose>) -> __swift_bridge__$Option$FfiMaskedPurpose {
        if let v = val {
            return __swift_bridge__$Option$FfiMaskedPurpose(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiMaskedPurpose(is_some: false, val: __swift_bridge__$FfiMaskedPurpose())
        }
    }
}


extension FfiJmapSessionRef {
    public func masked_email_access() -> FfiMaskedAccess {
        __swift_bridge__$FfiJmapSession$masked_email_access(ptr).intoSwiftRepr()
    }

    public func cached_masked_emails() async throws -> FfiMaskedList {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiMaskedListAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$cached_masked_emails>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiMaskedListAndFfiError$ResultOk: wrapper.cb(.success(FfiMaskedList(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiMaskedListAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiMaskedList, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$cached_masked_emails(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$cached_masked_emails(wrapperPtr, onComplete, ptr)
        })
    }
    class CbWrapper$FfiJmapSession$cached_masked_emails {
        var cb: (Result<FfiMaskedList, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiMaskedList, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func masked_emails() async throws -> FfiMaskedList {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiMaskedListAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$masked_emails>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiMaskedListAndFfiError$ResultOk: wrapper.cb(.success(FfiMaskedList(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiMaskedListAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiMaskedList, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$masked_emails(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$masked_emails(wrapperPtr, onComplete, ptr)
        })
    }
    class CbWrapper$FfiJmapSession$masked_emails {
        var cb: (Result<FfiMaskedList, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiMaskedList, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func set_masked_state<GenericIntoRustString: IntoRustString>(_ id: GenericIntoRustString, _ state: FfiMaskedState) async throws -> FfiMaskedState {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiMaskedStateAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$set_masked_state>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiMaskedStateAndFfiError$ResultOk: wrapper.cb(.success(rustFnRetVal.payload.ok.intoSwiftRepr())) case __swift_bridge__$ResultFfiMaskedStateAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiMaskedState, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$set_masked_state(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$set_masked_state(wrapperPtr, onComplete, ptr, { let rustString = id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), state.intoFfiRepr())
        })
    }
    class CbWrapper$FfiJmapSession$set_masked_state {
        var cb: (Result<FfiMaskedState, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiMaskedState, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func create_masked_email<GenericIntoRustString: IntoRustString>(_ site: GenericIntoRustString, _ note: GenericIntoRustString) async throws -> FfiMaskedEmail {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiMaskedEmailAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$create_masked_email>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiMaskedEmailAndFfiError$ResultOk: wrapper.cb(.success(rustFnRetVal.payload.ok.intoSwiftRepr())) case __swift_bridge__$ResultFfiMaskedEmailAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiMaskedEmail, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$create_masked_email(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$create_masked_email(wrapperPtr, onComplete, ptr, { let rustString = site.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = note.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
        })
    }
    class CbWrapper$FfiJmapSession$create_masked_email {
        var cb: (Result<FfiMaskedEmail, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiMaskedEmail, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func edit_masked_email<GenericIntoRustString: IntoRustString>(_ id: GenericIntoRustString, _ site: GenericIntoRustString, _ note: GenericIntoRustString) async throws -> FfiMaskedPurpose {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiMaskedPurposeAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$edit_masked_email>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiMaskedPurposeAndFfiError$ResultOk: wrapper.cb(.success(rustFnRetVal.payload.ok.intoSwiftRepr())) case __swift_bridge__$ResultFfiMaskedPurposeAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiMaskedPurpose, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$edit_masked_email(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$edit_masked_email(wrapperPtr, onComplete, ptr, { let rustString = id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = site.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = note.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
        })
    }
    class CbWrapper$FfiJmapSession$edit_masked_email {
        var cb: (Result<FfiMaskedPurpose, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiMaskedPurpose, Error>) -> ()) {
            self.cb = cb
        }
    }
}

public class FfiMaskedList: FfiMaskedListRefMut {
    var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$FfiMaskedList$_free(ptr)
        }
    }
}
public class FfiMaskedListRefMut: FfiMaskedListRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class FfiMaskedListRef {
    var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension FfiMaskedListRef {
    public func masked_count() -> UInt {
        __swift_bridge__$FfiMaskedList$masked_count(ptr)
    }

    public func masked_at(_ index: UInt) -> Optional<FfiMaskedEmail> {
        __swift_bridge__$FfiMaskedList$masked_at(ptr, index).intoSwiftRepr()
    }
}
extension FfiMaskedList: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiMaskedList$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiMaskedList$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: FfiMaskedList) {
        __swift_bridge__$Vec_FfiMaskedList$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_FfiMaskedList$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (FfiMaskedList(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiMaskedListRef> {
        let pointer = __swift_bridge__$Vec_FfiMaskedList$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiMaskedListRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiMaskedListRefMut> {
        let pointer = __swift_bridge__$Vec_FfiMaskedList$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiMaskedListRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<FfiMaskedListRef> {
        UnsafePointer<FfiMaskedListRef>(OpaquePointer(__swift_bridge__$Vec_FfiMaskedList$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiMaskedList$len(vecPtr)
    }
}



public func ffi_fixture_original() -> FfiOriginal {
    FfiOriginal(ptr: __swift_bridge__$ffi_fixture_original())
}
public func ffi_fixture_original_no_html() -> FfiOriginal {
    FfiOriginal(ptr: __swift_bridge__$ffi_fixture_original_no_html())
}
public func ffi_fixture_original_unshowable() -> FfiOriginal {
    FfiOriginal(ptr: __swift_bridge__$ffi_fixture_original_unshowable())
}
public func ffi_fixture_original_from_shop() -> FfiOriginal {
    FfiOriginal(ptr: __swift_bridge__$ffi_fixture_original_from_shop())
}
public enum FfiOriginalKind {
    case Html
    case NoHtml
    case Unshowable
}
extension FfiOriginalKind {
    func intoFfiRepr() -> __swift_bridge__$FfiOriginalKind {
        switch self {
            case FfiOriginalKind.Html:
                return __swift_bridge__$FfiOriginalKind(tag: __swift_bridge__$FfiOriginalKind$Html)
            case FfiOriginalKind.NoHtml:
                return __swift_bridge__$FfiOriginalKind(tag: __swift_bridge__$FfiOriginalKind$NoHtml)
            case FfiOriginalKind.Unshowable:
                return __swift_bridge__$FfiOriginalKind(tag: __swift_bridge__$FfiOriginalKind$Unshowable)
        }
    }
}
extension __swift_bridge__$FfiOriginalKind {
    func intoSwiftRepr() -> FfiOriginalKind {
        switch self.tag {
            case __swift_bridge__$FfiOriginalKind$Html:
                return FfiOriginalKind.Html
            case __swift_bridge__$FfiOriginalKind$NoHtml:
                return FfiOriginalKind.NoHtml
            case __swift_bridge__$FfiOriginalKind$Unshowable:
                return FfiOriginalKind.Unshowable
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiOriginalKind {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiOriginalKind> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiOriginalKind>) -> __swift_bridge__$Option$FfiOriginalKind {
        if let v = val {
            return __swift_bridge__$Option$FfiOriginalKind(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiOriginalKind(is_some: false, val: __swift_bridge__$FfiOriginalKind())
        }
    }
}
extension FfiOriginalKind: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiOriginalKind$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiOriginalKind$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiOriginalKind$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiOriginalKind$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiOriginalKind$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiOriginalKind$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiOriginalKind$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiOriginalKind$len(vecPtr)
    }
}


extension FfiJmapSessionRef {
    public func fetch_original<GenericIntoRustString: IntoRustString>(_ email_id: GenericIntoRustString) async throws -> FfiOriginal {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiOriginalAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$fetch_original>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiOriginalAndFfiError$ResultOk: wrapper.cb(.success(FfiOriginal(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiOriginalAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiOriginal, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$fetch_original(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$fetch_original(wrapperPtr, onComplete, ptr, { let rustString = email_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
        })
    }
    class CbWrapper$FfiJmapSession$fetch_original {
        var cb: (Result<FfiOriginal, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiOriginal, Error>) -> ()) {
            self.cb = cb
        }
    }
}

public class FfiOriginal: FfiOriginalRefMut {
    var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$FfiOriginal$_free(ptr)
        }
    }
}
public class FfiOriginalRefMut: FfiOriginalRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class FfiOriginalRef {
    var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension FfiOriginalRef {
    public func kind() -> FfiOriginalKind {
        __swift_bridge__$FfiOriginal$kind(ptr).intoSwiftRepr()
    }

    public func html() -> RustString {
        RustString(ptr: __swift_bridge__$FfiOriginal$html(ptr))
    }

    public func unshowable_reason() -> RustString {
        RustString(ptr: __swift_bridge__$FfiOriginal$unshowable_reason(ptr))
    }

    public func part_count() -> UInt {
        __swift_bridge__$FfiOriginal$part_count(ptr)
    }

    public func part_content_id(_ index: UInt) -> RustString {
        RustString(ptr: __swift_bridge__$FfiOriginal$part_content_id(ptr, index))
    }

    public func part_mime_type(_ index: UInt) -> RustString {
        RustString(ptr: __swift_bridge__$FfiOriginal$part_mime_type(ptr, index))
    }

    public func part_data(_ index: UInt) -> RustVec<UInt8> {
        RustVec(ptr: __swift_bridge__$FfiOriginal$part_data(ptr, index))
    }
}
extension FfiOriginal: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiOriginal$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiOriginal$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: FfiOriginal) {
        __swift_bridge__$Vec_FfiOriginal$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_FfiOriginal$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (FfiOriginal(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiOriginalRef> {
        let pointer = __swift_bridge__$Vec_FfiOriginal$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiOriginalRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiOriginalRefMut> {
        let pointer = __swift_bridge__$Vec_FfiOriginal$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiOriginalRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<FfiOriginalRef> {
        UnsafePointer<FfiOriginalRef>(OpaquePointer(__swift_bridge__$Vec_FfiOriginal$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiOriginal$len(vecPtr)
    }
}



public func ffi_fixture_outbox() -> FfiOutboxList {
    FfiOutboxList(ptr: __swift_bridge__$ffi_fixture_outbox())
}
public func ffi_fixture_echo_drained(_ value: FfiDrained) -> FfiDrained {
    __swift_bridge__$ffi_fixture_echo_drained(value.intoFfiRepr()).intoSwiftRepr()
}
public func ffi_fixture_echo_unqueued(_ value: FfiUnqueued) -> FfiUnqueued {
    __swift_bridge__$ffi_fixture_echo_unqueued(value.intoFfiRepr()).intoSwiftRepr()
}
public enum FfiSendState {
    case Queued
    case Sending
    case Failed
}
extension FfiSendState {
    func intoFfiRepr() -> __swift_bridge__$FfiSendState {
        switch self {
            case FfiSendState.Queued:
                return __swift_bridge__$FfiSendState(tag: __swift_bridge__$FfiSendState$Queued)
            case FfiSendState.Sending:
                return __swift_bridge__$FfiSendState(tag: __swift_bridge__$FfiSendState$Sending)
            case FfiSendState.Failed:
                return __swift_bridge__$FfiSendState(tag: __swift_bridge__$FfiSendState$Failed)
        }
    }
}
extension __swift_bridge__$FfiSendState {
    func intoSwiftRepr() -> FfiSendState {
        switch self.tag {
            case __swift_bridge__$FfiSendState$Queued:
                return FfiSendState.Queued
            case __swift_bridge__$FfiSendState$Sending:
                return FfiSendState.Sending
            case __swift_bridge__$FfiSendState$Failed:
                return FfiSendState.Failed
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiSendState {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiSendState> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiSendState>) -> __swift_bridge__$Option$FfiSendState {
        if let v = val {
            return __swift_bridge__$Option$FfiSendState(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiSendState(is_some: false, val: __swift_bridge__$FfiSendState())
        }
    }
}
extension FfiSendState: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiSendState$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiSendState$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiSendState$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiSendState$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiSendState$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiSendState$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiSendState$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiSendState$len(vecPtr)
    }
}
public struct FfiOutboxItem {
    public var draft_id: RustString
    public var to: RustString
    public var subject: RustString
    public var queued_at: Int64
    public var state: FfiSendState
    public var attempts: UInt32
    public var next_attempt_at: Optional<Int64>
    public var error: Optional<RustString>

    public init(draft_id: RustString,to: RustString,subject: RustString,queued_at: Int64,state: FfiSendState,attempts: UInt32,next_attempt_at: Optional<Int64>,error: Optional<RustString>) {
        self.draft_id = draft_id
        self.to = to
        self.subject = subject
        self.queued_at = queued_at
        self.state = state
        self.attempts = attempts
        self.next_attempt_at = next_attempt_at
        self.error = error
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiOutboxItem {
        { let val = self; return __swift_bridge__$FfiOutboxItem(draft_id: { let rustString = val.draft_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), to: { let rustString = val.to.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), subject: { let rustString = val.subject.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), queued_at: val.queued_at, state: val.state.intoFfiRepr(), attempts: val.attempts, next_attempt_at: val.next_attempt_at.intoFfiRepr(), error: { if let rustString = optionalStringIntoRustString(val.error) { rustString.isOwned = false; return rustString.ptr } else { return nil } }()); }()
    }
}
extension __swift_bridge__$FfiOutboxItem {
    @inline(__always)
    func intoSwiftRepr() -> FfiOutboxItem {
        { let val = self; return FfiOutboxItem(draft_id: RustString(ptr: val.draft_id), to: RustString(ptr: val.to), subject: RustString(ptr: val.subject), queued_at: val.queued_at, state: val.state.intoSwiftRepr(), attempts: val.attempts, next_attempt_at: val.next_attempt_at.intoSwiftRepr(), error: { let val = val.error; if val != nil { return RustString(ptr: val!) } else { return nil } }()); }()
    }
}
extension __swift_bridge__$Option$FfiOutboxItem {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiOutboxItem> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiOutboxItem>) -> __swift_bridge__$Option$FfiOutboxItem {
        if let v = val {
            return __swift_bridge__$Option$FfiOutboxItem(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiOutboxItem(is_some: false, val: __swift_bridge__$FfiOutboxItem())
        }
    }
}
public struct FfiDrained {
    public var sent: UInt32
    public var failed: UInt32
    public var next_attempt_at: Optional<Int64>

    public init(sent: UInt32,failed: UInt32,next_attempt_at: Optional<Int64>) {
        self.sent = sent
        self.failed = failed
        self.next_attempt_at = next_attempt_at
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiDrained {
        { let val = self; return __swift_bridge__$FfiDrained(sent: val.sent, failed: val.failed, next_attempt_at: val.next_attempt_at.intoFfiRepr()); }()
    }
}
extension __swift_bridge__$FfiDrained {
    @inline(__always)
    func intoSwiftRepr() -> FfiDrained {
        { let val = self; return FfiDrained(sent: val.sent, failed: val.failed, next_attempt_at: val.next_attempt_at.intoSwiftRepr()); }()
    }
}
extension __swift_bridge__$Option$FfiDrained {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiDrained> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiDrained>) -> __swift_bridge__$Option$FfiDrained {
        if let v = val {
            return __swift_bridge__$Option$FfiDrained(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiDrained(is_some: false, val: __swift_bridge__$FfiDrained())
        }
    }
}
public enum FfiUnqueued {
    case Done
    case Sending
    case NotQueued
}
extension FfiUnqueued {
    func intoFfiRepr() -> __swift_bridge__$FfiUnqueued {
        switch self {
            case FfiUnqueued.Done:
                return __swift_bridge__$FfiUnqueued(tag: __swift_bridge__$FfiUnqueued$Done)
            case FfiUnqueued.Sending:
                return __swift_bridge__$FfiUnqueued(tag: __swift_bridge__$FfiUnqueued$Sending)
            case FfiUnqueued.NotQueued:
                return __swift_bridge__$FfiUnqueued(tag: __swift_bridge__$FfiUnqueued$NotQueued)
        }
    }
}
extension __swift_bridge__$FfiUnqueued {
    func intoSwiftRepr() -> FfiUnqueued {
        switch self.tag {
            case __swift_bridge__$FfiUnqueued$Done:
                return FfiUnqueued.Done
            case __swift_bridge__$FfiUnqueued$Sending:
                return FfiUnqueued.Sending
            case __swift_bridge__$FfiUnqueued$NotQueued:
                return FfiUnqueued.NotQueued
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiUnqueued {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiUnqueued> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiUnqueued>) -> __swift_bridge__$Option$FfiUnqueued {
        if let v = val {
            return __swift_bridge__$Option$FfiUnqueued(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiUnqueued(is_some: false, val: __swift_bridge__$FfiUnqueued())
        }
    }
}
extension FfiUnqueued: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiUnqueued$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiUnqueued$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiUnqueued$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiUnqueued$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiUnqueued$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiUnqueued$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiUnqueued$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiUnqueued$len(vecPtr)
    }
}


extension FfiJmapSessionRef {
    public func queue_draft<GenericIntoRustString: IntoRustString>(_ draft_id: GenericIntoRustString) async throws -> FfiOutboxList {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiOutboxListAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$queue_draft>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiOutboxListAndFfiError$ResultOk: wrapper.cb(.success(FfiOutboxList(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiOutboxListAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiOutboxList, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$queue_draft(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$queue_draft(wrapperPtr, onComplete, ptr, { let rustString = draft_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
        })
    }
    class CbWrapper$FfiJmapSession$queue_draft {
        var cb: (Result<FfiOutboxList, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiOutboxList, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func drain_outbox() async throws -> FfiDrained {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiDrainedAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$drain_outbox>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiDrainedAndFfiError$ResultOk: wrapper.cb(.success(rustFnRetVal.payload.ok.intoSwiftRepr())) case __swift_bridge__$ResultFfiDrainedAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiDrained, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$drain_outbox(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$drain_outbox(wrapperPtr, onComplete, ptr)
        })
    }
    class CbWrapper$FfiJmapSession$drain_outbox {
        var cb: (Result<FfiDrained, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiDrained, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func retry_outbox<GenericIntoRustString: IntoRustString>(_ draft_id: GenericIntoRustString) async throws -> FfiOutboxList {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiOutboxListAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$retry_outbox>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiOutboxListAndFfiError$ResultOk: wrapper.cb(.success(FfiOutboxList(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiOutboxListAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiOutboxList, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$retry_outbox(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$retry_outbox(wrapperPtr, onComplete, ptr, { let rustString = draft_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
        })
    }
    class CbWrapper$FfiJmapSession$retry_outbox {
        var cb: (Result<FfiOutboxList, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiOutboxList, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func unqueue_outbox<GenericIntoRustString: IntoRustString>(_ draft_id: GenericIntoRustString) async throws -> FfiUnqueued {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiUnqueuedAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$unqueue_outbox>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiUnqueuedAndFfiError$ResultOk: wrapper.cb(.success(rustFnRetVal.payload.ok.intoSwiftRepr())) case __swift_bridge__$ResultFfiUnqueuedAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiUnqueued, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$unqueue_outbox(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$unqueue_outbox(wrapperPtr, onComplete, ptr, { let rustString = draft_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
        })
    }
    class CbWrapper$FfiJmapSession$unqueue_outbox {
        var cb: (Result<FfiUnqueued, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiUnqueued, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func outbox() async throws -> FfiOutboxList {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiOutboxListAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$outbox>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiOutboxListAndFfiError$ResultOk: wrapper.cb(.success(FfiOutboxList(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiOutboxListAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiOutboxList, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$outbox(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$outbox(wrapperPtr, onComplete, ptr)
        })
    }
    class CbWrapper$FfiJmapSession$outbox {
        var cb: (Result<FfiOutboxList, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiOutboxList, Error>) -> ()) {
            self.cb = cb
        }
    }
}

public class FfiOutboxList: FfiOutboxListRefMut {
    var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$FfiOutboxList$_free(ptr)
        }
    }
}
public class FfiOutboxListRefMut: FfiOutboxListRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class FfiOutboxListRef {
    var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension FfiOutboxListRef {
    public func outbox_count() -> UInt {
        __swift_bridge__$FfiOutboxList$outbox_count(ptr)
    }

    public func outbox_at(_ index: UInt) -> Optional<FfiOutboxItem> {
        __swift_bridge__$FfiOutboxList$outbox_at(ptr, index).intoSwiftRepr()
    }
}
extension FfiOutboxList: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiOutboxList$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiOutboxList$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: FfiOutboxList) {
        __swift_bridge__$Vec_FfiOutboxList$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_FfiOutboxList$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (FfiOutboxList(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiOutboxListRef> {
        let pointer = __swift_bridge__$Vec_FfiOutboxList$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiOutboxListRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiOutboxListRefMut> {
        let pointer = __swift_bridge__$Vec_FfiOutboxList$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiOutboxListRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<FfiOutboxListRef> {
        UnsafePointer<FfiOutboxListRef>(OpaquePointer(__swift_bridge__$Vec_FfiOutboxList$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiOutboxList$len(vecPtr)
    }
}



public func ffi_refresh_gate() -> FfiRefreshGate {
    FfiRefreshGate(ptr: __swift_bridge__$ffi_refresh_gate())
}
public func ffi_refresh_stuck_after_secs() -> Double {
    __swift_bridge__$ffi_refresh_stuck_after_secs()
}
public func ffi_sync_retry() -> FfiSyncRetry {
    FfiSyncRetry(ptr: __swift_bridge__$ffi_sync_retry())
}
public func ffi_read_guard() -> FfiReadGuard {
    FfiReadGuard(ptr: __swift_bridge__$ffi_read_guard())
}
public func ffi_respond(_ recovery: FfiRecovery, _ doing: FfiDoing) -> FfiResponse {
    __swift_bridge__$ffi_respond(recovery.intoFfiRepr(), doing.intoFfiRepr()).intoSwiftRepr()
}
public func ffi_reconnect_delay(_ failures: UInt32) -> UInt64 {
    __swift_bridge__$ffi_reconnect_delay(failures)
}
public func ffi_poll_interval_secs() -> Double {
    __swift_bridge__$ffi_poll_interval_secs()
}
public func ffi_push_reprobe_after_secs() -> Double {
    __swift_bridge__$ffi_push_reprobe_after_secs()
}
public func ffi_mark_read_count() -> UInt32 {
    __swift_bridge__$ffi_mark_read_count()
}
public func ffi_mark_read_at(_ index: UInt32) -> FfiMarkRead {
    __swift_bridge__$ffi_mark_read_at(index).intoSwiftRepr()
}
public func ffi_mark_read_default() -> FfiMarkRead {
    __swift_bridge__$ffi_mark_read_default().intoSwiftRepr()
}
public func ffi_mark_read_label(_ choice: FfiMarkRead) -> RustString {
    RustString(ptr: __swift_bridge__$ffi_mark_read_label(choice.intoFfiRepr()))
}
public func ffi_mark_read_key(_ choice: FfiMarkRead) -> RustString {
    RustString(ptr: __swift_bridge__$ffi_mark_read_key(choice.intoFfiRepr()))
}
public func ffi_mark_read_from_key<GenericToRustStr: ToRustStr>(_ key: GenericToRustStr) -> FfiMarkRead {
    return key.toRustStr({ keyAsRustStr in
        __swift_bridge__$ffi_mark_read_from_key(keyAsRustStr).intoSwiftRepr()
    })
}
public func ffi_mark_read_delay_ms(_ choice: FfiMarkRead) -> Optional<UInt64> {
    __swift_bridge__$ffi_mark_read_delay_ms(choice.intoFfiRepr()).intoSwiftRepr()
}
public func ffi_all_rights() -> UInt16 {
    __swift_bridge__$ffi_all_rights()
}
public func ffi_flag_refusal<GenericIntoRustString: IntoRustString>(_ rights: UInt16, _ mailbox: GenericIntoRustString, _ flag: GenericIntoRustString) -> Optional<RustString> {
    { let val = __swift_bridge__$ffi_flag_refusal(rights, { let rustString = mailbox.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = flag.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val != nil { return RustString(ptr: val!) } else { return nil } }()
}
public func ffi_move_refusal<GenericIntoRustString: IntoRustString>(_ from_rights: UInt16, _ from_mailbox: GenericIntoRustString, _ to_rights: UInt16, _ to_mailbox: GenericIntoRustString) -> Optional<RustString> {
    { let val = __swift_bridge__$ffi_move_refusal(from_rights, { let rustString = from_mailbox.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), to_rights, { let rustString = to_mailbox.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val != nil { return RustString(ptr: val!) } else { return nil } }()
}
public enum FfiRecovery {
    case Reconnect
    case RetryLater
    case NeedsCredentials
    case Resync
    case Permanent
}
extension FfiRecovery {
    func intoFfiRepr() -> __swift_bridge__$FfiRecovery {
        switch self {
            case FfiRecovery.Reconnect:
                return __swift_bridge__$FfiRecovery(tag: __swift_bridge__$FfiRecovery$Reconnect)
            case FfiRecovery.RetryLater:
                return __swift_bridge__$FfiRecovery(tag: __swift_bridge__$FfiRecovery$RetryLater)
            case FfiRecovery.NeedsCredentials:
                return __swift_bridge__$FfiRecovery(tag: __swift_bridge__$FfiRecovery$NeedsCredentials)
            case FfiRecovery.Resync:
                return __swift_bridge__$FfiRecovery(tag: __swift_bridge__$FfiRecovery$Resync)
            case FfiRecovery.Permanent:
                return __swift_bridge__$FfiRecovery(tag: __swift_bridge__$FfiRecovery$Permanent)
        }
    }
}
extension __swift_bridge__$FfiRecovery {
    func intoSwiftRepr() -> FfiRecovery {
        switch self.tag {
            case __swift_bridge__$FfiRecovery$Reconnect:
                return FfiRecovery.Reconnect
            case __swift_bridge__$FfiRecovery$RetryLater:
                return FfiRecovery.RetryLater
            case __swift_bridge__$FfiRecovery$NeedsCredentials:
                return FfiRecovery.NeedsCredentials
            case __swift_bridge__$FfiRecovery$Resync:
                return FfiRecovery.Resync
            case __swift_bridge__$FfiRecovery$Permanent:
                return FfiRecovery.Permanent
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiRecovery {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiRecovery> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiRecovery>) -> __swift_bridge__$Option$FfiRecovery {
        if let v = val {
            return __swift_bridge__$Option$FfiRecovery(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiRecovery(is_some: false, val: __swift_bridge__$FfiRecovery())
        }
    }
}
extension FfiRecovery: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiRecovery$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiRecovery$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiRecovery$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiRecovery$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiRecovery$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiRecovery$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiRecovery$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiRecovery$len(vecPtr)
    }
}
public enum FfiDoing {
    case Connect
    case Sync
    case Action
}
extension FfiDoing {
    func intoFfiRepr() -> __swift_bridge__$FfiDoing {
        switch self {
            case FfiDoing.Connect:
                return __swift_bridge__$FfiDoing(tag: __swift_bridge__$FfiDoing$Connect)
            case FfiDoing.Sync:
                return __swift_bridge__$FfiDoing(tag: __swift_bridge__$FfiDoing$Sync)
            case FfiDoing.Action:
                return __swift_bridge__$FfiDoing(tag: __swift_bridge__$FfiDoing$Action)
        }
    }
}
extension __swift_bridge__$FfiDoing {
    func intoSwiftRepr() -> FfiDoing {
        switch self.tag {
            case __swift_bridge__$FfiDoing$Connect:
                return FfiDoing.Connect
            case __swift_bridge__$FfiDoing$Sync:
                return FfiDoing.Sync
            case __swift_bridge__$FfiDoing$Action:
                return FfiDoing.Action
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiDoing {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiDoing> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiDoing>) -> __swift_bridge__$Option$FfiDoing {
        if let v = val {
            return __swift_bridge__$Option$FfiDoing(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiDoing(is_some: false, val: __swift_bridge__$FfiDoing())
        }
    }
}
extension FfiDoing: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiDoing$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiDoing$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiDoing$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiDoing$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiDoing$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiDoing$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiDoing$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiDoing$len(vecPtr)
    }
}
public enum FfiResponse {
    case Reconnect
    case PromptCredentials
    case Resync
    case RetryLater
    case Report
}
extension FfiResponse {
    func intoFfiRepr() -> __swift_bridge__$FfiResponse {
        switch self {
            case FfiResponse.Reconnect:
                return __swift_bridge__$FfiResponse(tag: __swift_bridge__$FfiResponse$Reconnect)
            case FfiResponse.PromptCredentials:
                return __swift_bridge__$FfiResponse(tag: __swift_bridge__$FfiResponse$PromptCredentials)
            case FfiResponse.Resync:
                return __swift_bridge__$FfiResponse(tag: __swift_bridge__$FfiResponse$Resync)
            case FfiResponse.RetryLater:
                return __swift_bridge__$FfiResponse(tag: __swift_bridge__$FfiResponse$RetryLater)
            case FfiResponse.Report:
                return __swift_bridge__$FfiResponse(tag: __swift_bridge__$FfiResponse$Report)
        }
    }
}
extension __swift_bridge__$FfiResponse {
    func intoSwiftRepr() -> FfiResponse {
        switch self.tag {
            case __swift_bridge__$FfiResponse$Reconnect:
                return FfiResponse.Reconnect
            case __swift_bridge__$FfiResponse$PromptCredentials:
                return FfiResponse.PromptCredentials
            case __swift_bridge__$FfiResponse$Resync:
                return FfiResponse.Resync
            case __swift_bridge__$FfiResponse$RetryLater:
                return FfiResponse.RetryLater
            case __swift_bridge__$FfiResponse$Report:
                return FfiResponse.Report
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiResponse {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiResponse> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiResponse>) -> __swift_bridge__$Option$FfiResponse {
        if let v = val {
            return __swift_bridge__$Option$FfiResponse(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiResponse(is_some: false, val: __swift_bridge__$FfiResponse())
        }
    }
}
extension FfiResponse: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiResponse$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiResponse$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiResponse$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiResponse$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiResponse$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiResponse$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiResponse$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiResponse$len(vecPtr)
    }
}
public enum FfiUrgency {
    case Routine
    case Forced
}
extension FfiUrgency {
    func intoFfiRepr() -> __swift_bridge__$FfiUrgency {
        switch self {
            case FfiUrgency.Routine:
                return __swift_bridge__$FfiUrgency(tag: __swift_bridge__$FfiUrgency$Routine)
            case FfiUrgency.Forced:
                return __swift_bridge__$FfiUrgency(tag: __swift_bridge__$FfiUrgency$Forced)
        }
    }
}
extension __swift_bridge__$FfiUrgency {
    func intoSwiftRepr() -> FfiUrgency {
        switch self.tag {
            case __swift_bridge__$FfiUrgency$Routine:
                return FfiUrgency.Routine
            case __swift_bridge__$FfiUrgency$Forced:
                return FfiUrgency.Forced
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiUrgency {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiUrgency> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiUrgency>) -> __swift_bridge__$Option$FfiUrgency {
        if let v = val {
            return __swift_bridge__$Option$FfiUrgency(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiUrgency(is_some: false, val: __swift_bridge__$FfiUrgency())
        }
    }
}
extension FfiUrgency: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiUrgency$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiUrgency$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiUrgency$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiUrgency$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiUrgency$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiUrgency$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiUrgency$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiUrgency$len(vecPtr)
    }
}
public enum FfiRefreshDecision {
    case Start(ticket: UInt64)
    case Queued
    case Throttled(since_last_ms: UInt64)
    case Restart(abandoned: UInt64, ticket: UInt64)
}
extension FfiRefreshDecision {
    func intoFfiRepr() -> __swift_bridge__$FfiRefreshDecision {
        switch self {
            case FfiRefreshDecision.Start(let ticket):
                return __swift_bridge__$FfiRefreshDecision(tag: __swift_bridge__$FfiRefreshDecision$Start, payload: __swift_bridge__$FfiRefreshDecisionFields(Start: __swift_bridge__$FfiRefreshDecision$FieldOfStart(ticket: ticket)))
            case FfiRefreshDecision.Queued:
                return {var val = __swift_bridge__$FfiRefreshDecision(); val.tag = __swift_bridge__$FfiRefreshDecision$Queued; return val }()
            case FfiRefreshDecision.Throttled(let since_last_ms):
                return __swift_bridge__$FfiRefreshDecision(tag: __swift_bridge__$FfiRefreshDecision$Throttled, payload: __swift_bridge__$FfiRefreshDecisionFields(Throttled: __swift_bridge__$FfiRefreshDecision$FieldOfThrottled(since_last_ms: since_last_ms)))
            case FfiRefreshDecision.Restart(let abandoned, let ticket):
                return __swift_bridge__$FfiRefreshDecision(tag: __swift_bridge__$FfiRefreshDecision$Restart, payload: __swift_bridge__$FfiRefreshDecisionFields(Restart: __swift_bridge__$FfiRefreshDecision$FieldOfRestart(abandoned: abandoned, ticket: ticket)))
        }
    }
}
extension __swift_bridge__$FfiRefreshDecision {
    func intoSwiftRepr() -> FfiRefreshDecision {
        switch self.tag {
            case __swift_bridge__$FfiRefreshDecision$Start:
                return FfiRefreshDecision.Start(ticket: self.payload.Start.ticket)
            case __swift_bridge__$FfiRefreshDecision$Queued:
                return FfiRefreshDecision.Queued
            case __swift_bridge__$FfiRefreshDecision$Throttled:
                return FfiRefreshDecision.Throttled(since_last_ms: self.payload.Throttled.since_last_ms)
            case __swift_bridge__$FfiRefreshDecision$Restart:
                return FfiRefreshDecision.Restart(abandoned: self.payload.Restart.abandoned, ticket: self.payload.Restart.ticket)
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiRefreshDecision {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiRefreshDecision> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiRefreshDecision>) -> __swift_bridge__$Option$FfiRefreshDecision {
        if let v = val {
            return __swift_bridge__$Option$FfiRefreshDecision(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiRefreshDecision(is_some: false, val: __swift_bridge__$FfiRefreshDecision())
        }
    }
}
public enum FfiFinish {
    case Done
    case RunQueued
    case Stale
}
extension FfiFinish {
    func intoFfiRepr() -> __swift_bridge__$FfiFinish {
        switch self {
            case FfiFinish.Done:
                return __swift_bridge__$FfiFinish(tag: __swift_bridge__$FfiFinish$Done)
            case FfiFinish.RunQueued:
                return __swift_bridge__$FfiFinish(tag: __swift_bridge__$FfiFinish$RunQueued)
            case FfiFinish.Stale:
                return __swift_bridge__$FfiFinish(tag: __swift_bridge__$FfiFinish$Stale)
        }
    }
}
extension __swift_bridge__$FfiFinish {
    func intoSwiftRepr() -> FfiFinish {
        switch self.tag {
            case __swift_bridge__$FfiFinish$Done:
                return FfiFinish.Done
            case __swift_bridge__$FfiFinish$RunQueued:
                return FfiFinish.RunQueued
            case __swift_bridge__$FfiFinish$Stale:
                return FfiFinish.Stale
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiFinish {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiFinish> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiFinish>) -> __swift_bridge__$Option$FfiFinish {
        if let v = val {
            return __swift_bridge__$Option$FfiFinish(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiFinish(is_some: false, val: __swift_bridge__$FfiFinish())
        }
    }
}
extension FfiFinish: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiFinish$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiFinish$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiFinish$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiFinish$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiFinish$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiFinish$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiFinish$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiFinish$len(vecPtr)
    }
}

public class FfiRefreshGate: FfiRefreshGateRefMut {
    var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$FfiRefreshGate$_free(ptr)
        }
    }
}
public class FfiRefreshGateRefMut: FfiRefreshGateRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
extension FfiRefreshGateRefMut {
    public func request(_ urgency: FfiUrgency, _ now_secs: Double) -> FfiRefreshDecision {
        __swift_bridge__$FfiRefreshGate$request(ptr, urgency.intoFfiRepr(), now_secs).intoSwiftRepr()
    }

    public func finish(_ ticket: UInt64) -> FfiFinish {
        __swift_bridge__$FfiRefreshGate$finish(ptr, ticket).intoSwiftRepr()
    }

    public func reset() {
        __swift_bridge__$FfiRefreshGate$reset(ptr)
    }
}
public class FfiRefreshGateRef {
    var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension FfiRefreshGateRef {
    public func running() -> Optional<UInt64> {
        __swift_bridge__$FfiRefreshGate$running(ptr).intoSwiftRepr()
    }

    public func is_queued() -> Bool {
        __swift_bridge__$FfiRefreshGate$is_queued(ptr)
    }

    public func is_stuck(_ now_secs: Double) -> Bool {
        __swift_bridge__$FfiRefreshGate$is_stuck(ptr, now_secs)
    }
}
extension FfiRefreshGate: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiRefreshGate$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiRefreshGate$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: FfiRefreshGate) {
        __swift_bridge__$Vec_FfiRefreshGate$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_FfiRefreshGate$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (FfiRefreshGate(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiRefreshGateRef> {
        let pointer = __swift_bridge__$Vec_FfiRefreshGate$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiRefreshGateRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiRefreshGateRefMut> {
        let pointer = __swift_bridge__$Vec_FfiRefreshGate$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiRefreshGateRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<FfiRefreshGateRef> {
        UnsafePointer<FfiRefreshGateRef>(OpaquePointer(__swift_bridge__$Vec_FfiRefreshGate$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiRefreshGate$len(vecPtr)
    }
}

public struct FfiRetry {
    public var after_secs: Double
    public var ticket: UInt64

    public init(after_secs: Double,ticket: UInt64) {
        self.after_secs = after_secs
        self.ticket = ticket
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiRetry {
        { let val = self; return __swift_bridge__$FfiRetry(after_secs: val.after_secs, ticket: val.ticket); }()
    }
}
extension __swift_bridge__$FfiRetry {
    @inline(__always)
    func intoSwiftRepr() -> FfiRetry {
        { let val = self; return FfiRetry(after_secs: val.after_secs, ticket: val.ticket); }()
    }
}
extension __swift_bridge__$Option$FfiRetry {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiRetry> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiRetry>) -> __swift_bridge__$Option$FfiRetry {
        if let v = val {
            return __swift_bridge__$Option$FfiRetry(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiRetry(is_some: false, val: __swift_bridge__$FfiRetry())
        }
    }
}

public class FfiSyncRetry: FfiSyncRetryRefMut {
    var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$FfiSyncRetry$_free(ptr)
        }
    }
}
public class FfiSyncRetryRefMut: FfiSyncRetryRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
extension FfiSyncRetryRefMut {
    public func failed() -> FfiRetry {
        __swift_bridge__$FfiSyncRetry$failed(ptr).intoSwiftRepr()
    }

    public func succeeded() {
        __swift_bridge__$FfiSyncRetry$succeeded(ptr)
    }
}
public class FfiSyncRetryRef {
    var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension FfiSyncRetryRef {
    public func due(_ ticket: UInt64) -> Bool {
        __swift_bridge__$FfiSyncRetry$due(ptr, ticket)
    }
}
extension FfiSyncRetry: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiSyncRetry$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiSyncRetry$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: FfiSyncRetry) {
        __swift_bridge__$Vec_FfiSyncRetry$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_FfiSyncRetry$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (FfiSyncRetry(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiSyncRetryRef> {
        let pointer = __swift_bridge__$Vec_FfiSyncRetry$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiSyncRetryRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiSyncRetryRefMut> {
        let pointer = __swift_bridge__$Vec_FfiSyncRetry$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiSyncRetryRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<FfiSyncRetryRef> {
        UnsafePointer<FfiSyncRetryRef>(OpaquePointer(__swift_bridge__$Vec_FfiSyncRetry$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiSyncRetry$len(vecPtr)
    }
}


public class FfiReadGuard: FfiReadGuardRefMut {
    var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$FfiReadGuard$_free(ptr)
        }
    }
}
public class FfiReadGuardRefMut: FfiReadGuardRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
extension FfiReadGuardRefMut {
    public func changed() {
        __swift_bridge__$FfiReadGuard$changed(ptr)
    }
}
public class FfiReadGuardRef {
    var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension FfiReadGuardRef {
    public func reading() -> UInt64 {
        __swift_bridge__$FfiReadGuard$reading(ptr)
    }

    public func current(_ ticket: UInt64) -> Bool {
        __swift_bridge__$FfiReadGuard$current(ptr, ticket)
    }
}
extension FfiReadGuard: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiReadGuard$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiReadGuard$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: FfiReadGuard) {
        __swift_bridge__$Vec_FfiReadGuard$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_FfiReadGuard$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (FfiReadGuard(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiReadGuardRef> {
        let pointer = __swift_bridge__$Vec_FfiReadGuard$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiReadGuardRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiReadGuardRefMut> {
        let pointer = __swift_bridge__$Vec_FfiReadGuard$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiReadGuardRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<FfiReadGuardRef> {
        UnsafePointer<FfiReadGuardRef>(OpaquePointer(__swift_bridge__$Vec_FfiReadGuard$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiReadGuard$len(vecPtr)
    }
}

public enum FfiMarkRead {
    case Immediately
    case After2s
    case After5s
    case After10s
    case Never
}
extension FfiMarkRead {
    func intoFfiRepr() -> __swift_bridge__$FfiMarkRead {
        switch self {
            case FfiMarkRead.Immediately:
                return __swift_bridge__$FfiMarkRead(tag: __swift_bridge__$FfiMarkRead$Immediately)
            case FfiMarkRead.After2s:
                return __swift_bridge__$FfiMarkRead(tag: __swift_bridge__$FfiMarkRead$After2s)
            case FfiMarkRead.After5s:
                return __swift_bridge__$FfiMarkRead(tag: __swift_bridge__$FfiMarkRead$After5s)
            case FfiMarkRead.After10s:
                return __swift_bridge__$FfiMarkRead(tag: __swift_bridge__$FfiMarkRead$After10s)
            case FfiMarkRead.Never:
                return __swift_bridge__$FfiMarkRead(tag: __swift_bridge__$FfiMarkRead$Never)
        }
    }
}
extension __swift_bridge__$FfiMarkRead {
    func intoSwiftRepr() -> FfiMarkRead {
        switch self.tag {
            case __swift_bridge__$FfiMarkRead$Immediately:
                return FfiMarkRead.Immediately
            case __swift_bridge__$FfiMarkRead$After2s:
                return FfiMarkRead.After2s
            case __swift_bridge__$FfiMarkRead$After5s:
                return FfiMarkRead.After5s
            case __swift_bridge__$FfiMarkRead$After10s:
                return FfiMarkRead.After10s
            case __swift_bridge__$FfiMarkRead$Never:
                return FfiMarkRead.Never
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiMarkRead {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiMarkRead> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiMarkRead>) -> __swift_bridge__$Option$FfiMarkRead {
        if let v = val {
            return __swift_bridge__$Option$FfiMarkRead(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiMarkRead(is_some: false, val: __swift_bridge__$FfiMarkRead())
        }
    }
}
extension FfiMarkRead: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiMarkRead$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiMarkRead$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiMarkRead$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiMarkRead$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiMarkRead$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiMarkRead$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiMarkRead$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiMarkRead$len(vecPtr)
    }
}


public func ffi_push_waiter() -> FfiPushWaiter {
    FfiPushWaiter(ptr: __swift_bridge__$ffi_push_waiter())
}
public func ffi_fixture_push_change() -> FfiPushChange {
    __swift_bridge__$ffi_fixture_push_change().intoSwiftRepr()
}
public enum FfiPushKind {
    case Changed
    case Reconnect
    case Poll
    case Nothing
}
extension FfiPushKind {
    func intoFfiRepr() -> __swift_bridge__$FfiPushKind {
        switch self {
            case FfiPushKind.Changed:
                return __swift_bridge__$FfiPushKind(tag: __swift_bridge__$FfiPushKind$Changed)
            case FfiPushKind.Reconnect:
                return __swift_bridge__$FfiPushKind(tag: __swift_bridge__$FfiPushKind$Reconnect)
            case FfiPushKind.Poll:
                return __swift_bridge__$FfiPushKind(tag: __swift_bridge__$FfiPushKind$Poll)
            case FfiPushKind.Nothing:
                return __swift_bridge__$FfiPushKind(tag: __swift_bridge__$FfiPushKind$Nothing)
        }
    }
}
extension __swift_bridge__$FfiPushKind {
    func intoSwiftRepr() -> FfiPushKind {
        switch self.tag {
            case __swift_bridge__$FfiPushKind$Changed:
                return FfiPushKind.Changed
            case __swift_bridge__$FfiPushKind$Reconnect:
                return FfiPushKind.Reconnect
            case __swift_bridge__$FfiPushKind$Poll:
                return FfiPushKind.Poll
            case __swift_bridge__$FfiPushKind$Nothing:
                return FfiPushKind.Nothing
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiPushKind {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiPushKind> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiPushKind>) -> __swift_bridge__$Option$FfiPushKind {
        if let v = val {
            return __swift_bridge__$Option$FfiPushKind(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiPushKind(is_some: false, val: __swift_bridge__$FfiPushKind())
        }
    }
}
extension FfiPushKind: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiPushKind$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiPushKind$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiPushKind$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiPushKind$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiPushKind$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiPushKind$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiPushKind$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiPushKind$len(vecPtr)
    }
}
public struct FfiPushChange {
    public var kind: FfiPushKind
    public var account_id: RustString
    public var types: RustString
    public var count: UInt64
    public var message: RustString

    public init(kind: FfiPushKind,account_id: RustString,types: RustString,count: UInt64,message: RustString) {
        self.kind = kind
        self.account_id = account_id
        self.types = types
        self.count = count
        self.message = message
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiPushChange {
        { let val = self; return __swift_bridge__$FfiPushChange(kind: val.kind.intoFfiRepr(), account_id: { let rustString = val.account_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), types: { let rustString = val.types.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), count: val.count, message: { let rustString = val.message.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); }()
    }
}
extension __swift_bridge__$FfiPushChange {
    @inline(__always)
    func intoSwiftRepr() -> FfiPushChange {
        { let val = self; return FfiPushChange(kind: val.kind.intoSwiftRepr(), account_id: RustString(ptr: val.account_id), types: RustString(ptr: val.types), count: val.count, message: RustString(ptr: val.message)); }()
    }
}
extension __swift_bridge__$Option$FfiPushChange {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiPushChange> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiPushChange>) -> __swift_bridge__$Option$FfiPushChange {
        if let v = val {
            return __swift_bridge__$Option$FfiPushChange(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiPushChange(is_some: false, val: __swift_bridge__$FfiPushChange())
        }
    }
}



public class FfiPushWaiter: FfiPushWaiterRefMut {
    var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$FfiPushWaiter$_free(ptr)
        }
    }
}
public class FfiPushWaiterRefMut: FfiPushWaiterRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class FfiPushWaiterRef {
    var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension FfiPushWaiterRef {
    public func watch(_ session: FfiJmapSessionRef) {
        __swift_bridge__$FfiPushWaiter$watch(ptr, session.ptr)
    }

    public func wait() async throws -> FfiPushChange {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiPushChangeAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiPushWaiter$wait>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiPushChangeAndFfiError$ResultOk: wrapper.cb(.success(rustFnRetVal.payload.ok.intoSwiftRepr())) case __swift_bridge__$ResultFfiPushChangeAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiPushChange, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiPushWaiter$wait(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiPushWaiter$wait(wrapperPtr, onComplete, ptr)
        })
    }
    class CbWrapper$FfiPushWaiter$wait {
        var cb: (Result<FfiPushChange, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiPushChange, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func seen<GenericIntoRustString: IntoRustString>(_ account_id: GenericIntoRustString, _ count: UInt64) {
        __swift_bridge__$FfiPushWaiter$seen(ptr, { let rustString = account_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), count)
    }
}
extension FfiPushWaiter: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiPushWaiter$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiPushWaiter$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: FfiPushWaiter) {
        __swift_bridge__$Vec_FfiPushWaiter$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_FfiPushWaiter$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (FfiPushWaiter(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiPushWaiterRef> {
        let pointer = __swift_bridge__$Vec_FfiPushWaiter$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiPushWaiterRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiPushWaiterRefMut> {
        let pointer = __swift_bridge__$Vec_FfiPushWaiter$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiPushWaiterRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<FfiPushWaiterRef> {
        UnsafePointer<FfiPushWaiterRef>(OpaquePointer(__swift_bridge__$Vec_FfiPushWaiter$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiPushWaiter$len(vecPtr)
    }
}



public func ffi_fixture_subscription_list() -> FfiSubscriptionList {
    FfiSubscriptionList(ptr: __swift_bridge__$ffi_fixture_subscription_list())
}
public func ffi_fixture_subscribed(_ state: FfiSubscriptionState) -> FfiSubscribed {
    __swift_bridge__$ffi_fixture_subscribed(state.intoFfiRepr()).intoSwiftRepr()
}
public func ffi_fixture_echo_push_target(_ value: FfiPushTarget) -> FfiPushTarget {
    __swift_bridge__$ffi_fixture_echo_push_target(value.intoFfiRepr()).intoSwiftRepr()
}
public func ffi_fixture_echo_unsubscribed(_ value: FfiUnsubscribed) -> FfiUnsubscribed {
    __swift_bridge__$ffi_fixture_echo_unsubscribed(value.intoFfiRepr()).intoSwiftRepr()
}
public func ffi_fixture_echo_push_access(_ value: FfiPushAccess) -> FfiPushAccess {
    __swift_bridge__$ffi_fixture_echo_push_access(value.intoFfiRepr()).intoSwiftRepr()
}
public struct FfiPushTarget {
    public var device_client_id: RustString
    public var url: RustString
    public var p256dh: RustString
    public var auth: RustString

    public init(device_client_id: RustString,url: RustString,p256dh: RustString,auth: RustString) {
        self.device_client_id = device_client_id
        self.url = url
        self.p256dh = p256dh
        self.auth = auth
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiPushTarget {
        { let val = self; return __swift_bridge__$FfiPushTarget(device_client_id: { let rustString = val.device_client_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), url: { let rustString = val.url.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), p256dh: { let rustString = val.p256dh.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), auth: { let rustString = val.auth.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); }()
    }
}
extension __swift_bridge__$FfiPushTarget {
    @inline(__always)
    func intoSwiftRepr() -> FfiPushTarget {
        { let val = self; return FfiPushTarget(device_client_id: RustString(ptr: val.device_client_id), url: RustString(ptr: val.url), p256dh: RustString(ptr: val.p256dh), auth: RustString(ptr: val.auth)); }()
    }
}
extension __swift_bridge__$Option$FfiPushTarget {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiPushTarget> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiPushTarget>) -> __swift_bridge__$Option$FfiPushTarget {
        if let v = val {
            return __swift_bridge__$Option$FfiPushTarget(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiPushTarget(is_some: false, val: __swift_bridge__$FfiPushTarget())
        }
    }
}
public enum FfiSubscriptionState {
    case Verified
    case AwaitsVerification
}
extension FfiSubscriptionState {
    func intoFfiRepr() -> __swift_bridge__$FfiSubscriptionState {
        switch self {
            case FfiSubscriptionState.Verified:
                return __swift_bridge__$FfiSubscriptionState(tag: __swift_bridge__$FfiSubscriptionState$Verified)
            case FfiSubscriptionState.AwaitsVerification:
                return __swift_bridge__$FfiSubscriptionState(tag: __swift_bridge__$FfiSubscriptionState$AwaitsVerification)
        }
    }
}
extension __swift_bridge__$FfiSubscriptionState {
    func intoSwiftRepr() -> FfiSubscriptionState {
        switch self.tag {
            case __swift_bridge__$FfiSubscriptionState$Verified:
                return FfiSubscriptionState.Verified
            case __swift_bridge__$FfiSubscriptionState$AwaitsVerification:
                return FfiSubscriptionState.AwaitsVerification
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiSubscriptionState {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiSubscriptionState> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiSubscriptionState>) -> __swift_bridge__$Option$FfiSubscriptionState {
        if let v = val {
            return __swift_bridge__$Option$FfiSubscriptionState(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiSubscriptionState(is_some: false, val: __swift_bridge__$FfiSubscriptionState())
        }
    }
}
extension FfiSubscriptionState: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiSubscriptionState$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiSubscriptionState$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiSubscriptionState$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiSubscriptionState$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiSubscriptionState$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiSubscriptionState$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiSubscriptionState$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiSubscriptionState$len(vecPtr)
    }
}
public struct FfiSubscribed {
    public var id: RustString
    public var state: FfiSubscriptionState

    public init(id: RustString,state: FfiSubscriptionState) {
        self.id = id
        self.state = state
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiSubscribed {
        { let val = self; return __swift_bridge__$FfiSubscribed(id: { let rustString = val.id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), state: val.state.intoFfiRepr()); }()
    }
}
extension __swift_bridge__$FfiSubscribed {
    @inline(__always)
    func intoSwiftRepr() -> FfiSubscribed {
        { let val = self; return FfiSubscribed(id: RustString(ptr: val.id), state: val.state.intoSwiftRepr()); }()
    }
}
extension __swift_bridge__$Option$FfiSubscribed {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiSubscribed> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiSubscribed>) -> __swift_bridge__$Option$FfiSubscribed {
        if let v = val {
            return __swift_bridge__$Option$FfiSubscribed(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiSubscribed(is_some: false, val: __swift_bridge__$FfiSubscribed())
        }
    }
}
public struct FfiUnsubscribed {
    public var destroyed: UInt32

    public init(destroyed: UInt32) {
        self.destroyed = destroyed
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiUnsubscribed {
        { let val = self; return __swift_bridge__$FfiUnsubscribed(destroyed: val.destroyed); }()
    }
}
extension __swift_bridge__$FfiUnsubscribed {
    @inline(__always)
    func intoSwiftRepr() -> FfiUnsubscribed {
        { let val = self; return FfiUnsubscribed(destroyed: val.destroyed); }()
    }
}
extension __swift_bridge__$Option$FfiUnsubscribed {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiUnsubscribed> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiUnsubscribed>) -> __swift_bridge__$Option$FfiUnsubscribed {
        if let v = val {
            return __swift_bridge__$Option$FfiUnsubscribed(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiUnsubscribed(is_some: false, val: __swift_bridge__$FfiUnsubscribed())
        }
    }
}
public struct FfiListedSubscription {
    public var id: RustString
    public var device_client_id: RustString
    public var host: RustString
    public var expires: Optional<RustString>
    public var types: Optional<RustString>

    public init(id: RustString,device_client_id: RustString,host: RustString,expires: Optional<RustString>,types: Optional<RustString>) {
        self.id = id
        self.device_client_id = device_client_id
        self.host = host
        self.expires = expires
        self.types = types
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiListedSubscription {
        { let val = self; return __swift_bridge__$FfiListedSubscription(id: { let rustString = val.id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), device_client_id: { let rustString = val.device_client_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), host: { let rustString = val.host.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), expires: { if let rustString = optionalStringIntoRustString(val.expires) { rustString.isOwned = false; return rustString.ptr } else { return nil } }(), types: { if let rustString = optionalStringIntoRustString(val.types) { rustString.isOwned = false; return rustString.ptr } else { return nil } }()); }()
    }
}
extension __swift_bridge__$FfiListedSubscription {
    @inline(__always)
    func intoSwiftRepr() -> FfiListedSubscription {
        { let val = self; return FfiListedSubscription(id: RustString(ptr: val.id), device_client_id: RustString(ptr: val.device_client_id), host: RustString(ptr: val.host), expires: { let val = val.expires; if val != nil { return RustString(ptr: val!) } else { return nil } }(), types: { let val = val.types; if val != nil { return RustString(ptr: val!) } else { return nil } }()); }()
    }
}
extension __swift_bridge__$Option$FfiListedSubscription {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiListedSubscription> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiListedSubscription>) -> __swift_bridge__$Option$FfiListedSubscription {
        if let v = val {
            return __swift_bridge__$Option$FfiListedSubscription(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiListedSubscription(is_some: false, val: __swift_bridge__$FfiListedSubscription())
        }
    }
}
public struct FfiPushAccess {
    public var api_url: RustString
    public var account_id: RustString
    public var authorization: RustString
    public var valid_until: Optional<RustString>

    public init(api_url: RustString,account_id: RustString,authorization: RustString,valid_until: Optional<RustString>) {
        self.api_url = api_url
        self.account_id = account_id
        self.authorization = authorization
        self.valid_until = valid_until
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiPushAccess {
        { let val = self; return __swift_bridge__$FfiPushAccess(api_url: { let rustString = val.api_url.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), account_id: { let rustString = val.account_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), authorization: { let rustString = val.authorization.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), valid_until: { if let rustString = optionalStringIntoRustString(val.valid_until) { rustString.isOwned = false; return rustString.ptr } else { return nil } }()); }()
    }
}
extension __swift_bridge__$FfiPushAccess {
    @inline(__always)
    func intoSwiftRepr() -> FfiPushAccess {
        { let val = self; return FfiPushAccess(api_url: RustString(ptr: val.api_url), account_id: RustString(ptr: val.account_id), authorization: RustString(ptr: val.authorization), valid_until: { let val = val.valid_until; if val != nil { return RustString(ptr: val!) } else { return nil } }()); }()
    }
}
extension __swift_bridge__$Option$FfiPushAccess {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiPushAccess> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiPushAccess>) -> __swift_bridge__$Option$FfiPushAccess {
        if let v = val {
            return __swift_bridge__$Option$FfiPushAccess(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiPushAccess(is_some: false, val: __swift_bridge__$FfiPushAccess())
        }
    }
}


extension FfiJmapSessionRef {
    public func push_subscribe<GenericIntoRustString: IntoRustString>(_ target: FfiPushTarget, _ verified: Optional<GenericIntoRustString>) async throws -> FfiSubscribed {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiSubscribedAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$push_subscribe>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiSubscribedAndFfiError$ResultOk: wrapper.cb(.success(rustFnRetVal.payload.ok.intoSwiftRepr())) case __swift_bridge__$ResultFfiSubscribedAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiSubscribed, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$push_subscribe(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$push_subscribe(wrapperPtr, onComplete, ptr, target.intoFfiRepr(), { if let rustString = optionalStringIntoRustString(verified) { rustString.isOwned = false; return rustString.ptr } else { return nil } }())
        })
    }
    class CbWrapper$FfiJmapSession$push_subscribe {
        var cb: (Result<FfiSubscribed, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiSubscribed, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func push_verify<GenericIntoRustString: IntoRustString>(_ id: GenericIntoRustString, _ code: GenericIntoRustString) async throws -> FfiSubscribed {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiSubscribedAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$push_verify>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiSubscribedAndFfiError$ResultOk: wrapper.cb(.success(rustFnRetVal.payload.ok.intoSwiftRepr())) case __swift_bridge__$ResultFfiSubscribedAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiSubscribed, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$push_verify(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$push_verify(wrapperPtr, onComplete, ptr, { let rustString = id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = code.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
        })
    }
    class CbWrapper$FfiJmapSession$push_verify {
        var cb: (Result<FfiSubscribed, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiSubscribed, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func push_unsubscribe<GenericIntoRustString: IntoRustString>(_ device_client_id: GenericIntoRustString) async throws -> FfiUnsubscribed {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiUnsubscribedAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$push_unsubscribe>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiUnsubscribedAndFfiError$ResultOk: wrapper.cb(.success(rustFnRetVal.payload.ok.intoSwiftRepr())) case __swift_bridge__$ResultFfiUnsubscribedAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiUnsubscribed, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$push_unsubscribe(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$push_unsubscribe(wrapperPtr, onComplete, ptr, { let rustString = device_client_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
        })
    }
    class CbWrapper$FfiJmapSession$push_unsubscribe {
        var cb: (Result<FfiUnsubscribed, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiUnsubscribed, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func push_subscriptions() async throws -> FfiSubscriptionList {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiSubscriptionListAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$push_subscriptions>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiSubscriptionListAndFfiError$ResultOk: wrapper.cb(.success(FfiSubscriptionList(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiSubscriptionListAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiSubscriptionList, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$push_subscriptions(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$push_subscriptions(wrapperPtr, onComplete, ptr)
        })
    }
    class CbWrapper$FfiJmapSession$push_subscriptions {
        var cb: (Result<FfiSubscriptionList, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiSubscriptionList, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func push_destroy<GenericIntoRustString: IntoRustString>(_ id: GenericIntoRustString) async throws -> FfiUnsubscribed {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiUnsubscribedAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$push_destroy>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiUnsubscribedAndFfiError$ResultOk: wrapper.cb(.success(rustFnRetVal.payload.ok.intoSwiftRepr())) case __swift_bridge__$ResultFfiUnsubscribedAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiUnsubscribed, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$push_destroy(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$push_destroy(wrapperPtr, onComplete, ptr, { let rustString = id.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
        })
    }
    class CbWrapper$FfiJmapSession$push_destroy {
        var cb: (Result<FfiUnsubscribed, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiUnsubscribed, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func push_access() async throws -> FfiPushAccess {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiPushAccessAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$push_access>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiPushAccessAndFfiError$ResultOk: wrapper.cb(.success(rustFnRetVal.payload.ok.intoSwiftRepr())) case __swift_bridge__$ResultFfiPushAccessAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiPushAccess, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$push_access(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$push_access(wrapperPtr, onComplete, ptr)
        })
    }
    class CbWrapper$FfiJmapSession$push_access {
        var cb: (Result<FfiPushAccess, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiPushAccess, Error>) -> ()) {
            self.cb = cb
        }
    }
}

public class FfiSubscriptionList: FfiSubscriptionListRefMut {
    var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$FfiSubscriptionList$_free(ptr)
        }
    }
}
public class FfiSubscriptionListRefMut: FfiSubscriptionListRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class FfiSubscriptionListRef {
    var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension FfiSubscriptionListRef {
    public func subscription_count() -> UInt {
        __swift_bridge__$FfiSubscriptionList$subscription_count(ptr)
    }

    public func subscription_at(_ index: UInt) -> Optional<FfiListedSubscription> {
        __swift_bridge__$FfiSubscriptionList$subscription_at(ptr, index).intoSwiftRepr()
    }
}
extension FfiSubscriptionList: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiSubscriptionList$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiSubscriptionList$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: FfiSubscriptionList) {
        __swift_bridge__$Vec_FfiSubscriptionList$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_FfiSubscriptionList$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (FfiSubscriptionList(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiSubscriptionListRef> {
        let pointer = __swift_bridge__$Vec_FfiSubscriptionList$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiSubscriptionListRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiSubscriptionListRefMut> {
        let pointer = __swift_bridge__$Vec_FfiSubscriptionList$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiSubscriptionListRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<FfiSubscriptionListRef> {
        UnsafePointer<FfiSubscriptionListRef>(OpaquePointer(__swift_bridge__$Vec_FfiSubscriptionList$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiSubscriptionList$len(vecPtr)
    }
}



public func ffi_rule_set_builder() -> FfiRuleSetBuilder {
    FfiRuleSetBuilder(ptr: __swift_bridge__$ffi_rule_set_builder())
}
public func ffi_is_rules_folder<GenericIntoRustString: IntoRustString>(_ name: GenericIntoRustString, _ parent_id: GenericIntoRustString, _ role: GenericIntoRustString) -> Bool {
    __swift_bridge__$ffi_is_rules_folder({ let rustString = name.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = parent_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = role.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
}
public func ffi_fixture_rules() -> FfiRules {
    FfiRules(ptr: __swift_bridge__$ffi_fixture_rules())
}
public enum FfiRulesState {
    case Nothing
    case Rules
    case Unreadable(why: RustString)
    case Newer(format: UInt32)
}
extension FfiRulesState {
    func intoFfiRepr() -> __swift_bridge__$FfiRulesState {
        switch self {
            case FfiRulesState.Nothing:
                return {var val = __swift_bridge__$FfiRulesState(); val.tag = __swift_bridge__$FfiRulesState$Nothing; return val }()
            case FfiRulesState.Rules:
                return {var val = __swift_bridge__$FfiRulesState(); val.tag = __swift_bridge__$FfiRulesState$Rules; return val }()
            case FfiRulesState.Unreadable(let why):
                return __swift_bridge__$FfiRulesState(tag: __swift_bridge__$FfiRulesState$Unreadable, payload: __swift_bridge__$FfiRulesStateFields(Unreadable: __swift_bridge__$FfiRulesState$FieldOfUnreadable(why: { let rustString = why.intoRustString(); rustString.isOwned = false; return rustString.ptr }())))
            case FfiRulesState.Newer(let format):
                return __swift_bridge__$FfiRulesState(tag: __swift_bridge__$FfiRulesState$Newer, payload: __swift_bridge__$FfiRulesStateFields(Newer: __swift_bridge__$FfiRulesState$FieldOfNewer(format: format)))
        }
    }
}
extension __swift_bridge__$FfiRulesState {
    func intoSwiftRepr() -> FfiRulesState {
        switch self.tag {
            case __swift_bridge__$FfiRulesState$Nothing:
                return FfiRulesState.Nothing
            case __swift_bridge__$FfiRulesState$Rules:
                return FfiRulesState.Rules
            case __swift_bridge__$FfiRulesState$Unreadable:
                return FfiRulesState.Unreadable(why: RustString(ptr: self.payload.Unreadable.why))
            case __swift_bridge__$FfiRulesState$Newer:
                return FfiRulesState.Newer(format: self.payload.Newer.format)
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiRulesState {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiRulesState> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiRulesState>) -> __swift_bridge__$Option$FfiRulesState {
        if let v = val {
            return __swift_bridge__$Option$FfiRulesState(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiRulesState(is_some: false, val: __swift_bridge__$FfiRulesState())
        }
    }
}
public enum FfiRuleScope {
    case AllAccounts
    case Account(username: RustString, account_id: RustString)
}
extension FfiRuleScope {
    func intoFfiRepr() -> __swift_bridge__$FfiRuleScope {
        switch self {
            case FfiRuleScope.AllAccounts:
                return {var val = __swift_bridge__$FfiRuleScope(); val.tag = __swift_bridge__$FfiRuleScope$AllAccounts; return val }()
            case FfiRuleScope.Account(let username, let account_id):
                return __swift_bridge__$FfiRuleScope(tag: __swift_bridge__$FfiRuleScope$Account, payload: __swift_bridge__$FfiRuleScopeFields(Account: __swift_bridge__$FfiRuleScope$FieldOfAccount(username: { let rustString = username.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), account_id: { let rustString = account_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }())))
        }
    }
}
extension __swift_bridge__$FfiRuleScope {
    func intoSwiftRepr() -> FfiRuleScope {
        switch self.tag {
            case __swift_bridge__$FfiRuleScope$AllAccounts:
                return FfiRuleScope.AllAccounts
            case __swift_bridge__$FfiRuleScope$Account:
                return FfiRuleScope.Account(username: RustString(ptr: self.payload.Account.username), account_id: RustString(ptr: self.payload.Account.account_id))
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiRuleScope {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiRuleScope> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiRuleScope>) -> __swift_bridge__$Option$FfiRuleScope {
        if let v = val {
            return __swift_bridge__$Option$FfiRuleScope(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiRuleScope(is_some: false, val: __swift_bridge__$FfiRuleScope())
        }
    }
}
public enum FfiRuleWhen {
    case AllHold
    case AnyHolds
}
extension FfiRuleWhen {
    func intoFfiRepr() -> __swift_bridge__$FfiRuleWhen {
        switch self {
            case FfiRuleWhen.AllHold:
                return __swift_bridge__$FfiRuleWhen(tag: __swift_bridge__$FfiRuleWhen$AllHold)
            case FfiRuleWhen.AnyHolds:
                return __swift_bridge__$FfiRuleWhen(tag: __swift_bridge__$FfiRuleWhen$AnyHolds)
        }
    }
}
extension __swift_bridge__$FfiRuleWhen {
    func intoSwiftRepr() -> FfiRuleWhen {
        switch self.tag {
            case __swift_bridge__$FfiRuleWhen$AllHold:
                return FfiRuleWhen.AllHold
            case __swift_bridge__$FfiRuleWhen$AnyHolds:
                return FfiRuleWhen.AnyHolds
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiRuleWhen {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiRuleWhen> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiRuleWhen>) -> __swift_bridge__$Option$FfiRuleWhen {
        if let v = val {
            return __swift_bridge__$Option$FfiRuleWhen(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiRuleWhen(is_some: false, val: __swift_bridge__$FfiRuleWhen())
        }
    }
}
extension FfiRuleWhen: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiRuleWhen$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiRuleWhen$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiRuleWhen$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiRuleWhen$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiRuleWhen$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiRuleWhen$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiRuleWhen$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiRuleWhen$len(vecPtr)
    }
}
public struct FfiRuleHead {
    public var id: RustString
    public var name: RustString
    public var scope: FfiRuleScope
    public var when: FfiRuleWhen

    public init(id: RustString,name: RustString,scope: FfiRuleScope,when: FfiRuleWhen) {
        self.id = id
        self.name = name
        self.scope = scope
        self.when = when
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiRuleHead {
        { let val = self; return __swift_bridge__$FfiRuleHead(id: { let rustString = val.id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), name: { let rustString = val.name.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), scope: val.scope.intoFfiRepr(), when: val.when.intoFfiRepr()); }()
    }
}
extension __swift_bridge__$FfiRuleHead {
    @inline(__always)
    func intoSwiftRepr() -> FfiRuleHead {
        { let val = self; return FfiRuleHead(id: RustString(ptr: val.id), name: RustString(ptr: val.name), scope: val.scope.intoSwiftRepr(), when: val.when.intoSwiftRepr()); }()
    }
}
extension __swift_bridge__$Option$FfiRuleHead {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiRuleHead> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiRuleHead>) -> __swift_bridge__$Option$FfiRuleHead {
        if let v = val {
            return __swift_bridge__$Option$FfiRuleHead(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiRuleHead(is_some: false, val: __swift_bridge__$FfiRuleHead())
        }
    }
}
public enum FfiConditionField {
    case From
    case To
    case Subject
    case ListId
    case SenderInContacts
}
extension FfiConditionField {
    func intoFfiRepr() -> __swift_bridge__$FfiConditionField {
        switch self {
            case FfiConditionField.From:
                return __swift_bridge__$FfiConditionField(tag: __swift_bridge__$FfiConditionField$From)
            case FfiConditionField.To:
                return __swift_bridge__$FfiConditionField(tag: __swift_bridge__$FfiConditionField$To)
            case FfiConditionField.Subject:
                return __swift_bridge__$FfiConditionField(tag: __swift_bridge__$FfiConditionField$Subject)
            case FfiConditionField.ListId:
                return __swift_bridge__$FfiConditionField(tag: __swift_bridge__$FfiConditionField$ListId)
            case FfiConditionField.SenderInContacts:
                return __swift_bridge__$FfiConditionField(tag: __swift_bridge__$FfiConditionField$SenderInContacts)
        }
    }
}
extension __swift_bridge__$FfiConditionField {
    func intoSwiftRepr() -> FfiConditionField {
        switch self.tag {
            case __swift_bridge__$FfiConditionField$From:
                return FfiConditionField.From
            case __swift_bridge__$FfiConditionField$To:
                return FfiConditionField.To
            case __swift_bridge__$FfiConditionField$Subject:
                return FfiConditionField.Subject
            case __swift_bridge__$FfiConditionField$ListId:
                return FfiConditionField.ListId
            case __swift_bridge__$FfiConditionField$SenderInContacts:
                return FfiConditionField.SenderInContacts
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiConditionField {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiConditionField> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiConditionField>) -> __swift_bridge__$Option$FfiConditionField {
        if let v = val {
            return __swift_bridge__$Option$FfiConditionField(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiConditionField(is_some: false, val: __swift_bridge__$FfiConditionField())
        }
    }
}
extension FfiConditionField: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiConditionField$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiConditionField$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiConditionField$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiConditionField$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiConditionField$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiConditionField$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiConditionField$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiConditionField$len(vecPtr)
    }
}
public enum FfiTextTest {
    case Is
    case Contains
}
extension FfiTextTest {
    func intoFfiRepr() -> __swift_bridge__$FfiTextTest {
        switch self {
            case FfiTextTest.Is:
                return __swift_bridge__$FfiTextTest(tag: __swift_bridge__$FfiTextTest$Is)
            case FfiTextTest.Contains:
                return __swift_bridge__$FfiTextTest(tag: __swift_bridge__$FfiTextTest$Contains)
        }
    }
}
extension __swift_bridge__$FfiTextTest {
    func intoSwiftRepr() -> FfiTextTest {
        switch self.tag {
            case __swift_bridge__$FfiTextTest$Is:
                return FfiTextTest.Is
            case __swift_bridge__$FfiTextTest$Contains:
                return FfiTextTest.Contains
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiTextTest {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiTextTest> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiTextTest>) -> __swift_bridge__$Option$FfiTextTest {
        if let v = val {
            return __swift_bridge__$Option$FfiTextTest(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiTextTest(is_some: false, val: __swift_bridge__$FfiTextTest())
        }
    }
}
extension FfiTextTest: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiTextTest$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiTextTest$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiTextTest$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiTextTest$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiTextTest$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiTextTest$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiTextTest$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiTextTest$len(vecPtr)
    }
}
public enum FfiSenderCheck {
    case None
    case DmarcPass
}
extension FfiSenderCheck {
    func intoFfiRepr() -> __swift_bridge__$FfiSenderCheck {
        switch self {
            case FfiSenderCheck.None:
                return __swift_bridge__$FfiSenderCheck(tag: __swift_bridge__$FfiSenderCheck$None)
            case FfiSenderCheck.DmarcPass:
                return __swift_bridge__$FfiSenderCheck(tag: __swift_bridge__$FfiSenderCheck$DmarcPass)
        }
    }
}
extension __swift_bridge__$FfiSenderCheck {
    func intoSwiftRepr() -> FfiSenderCheck {
        switch self.tag {
            case __swift_bridge__$FfiSenderCheck$None:
                return FfiSenderCheck.None
            case __swift_bridge__$FfiSenderCheck$DmarcPass:
                return FfiSenderCheck.DmarcPass
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiSenderCheck {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiSenderCheck> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiSenderCheck>) -> __swift_bridge__$Option$FfiSenderCheck {
        if let v = val {
            return __swift_bridge__$Option$FfiSenderCheck(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiSenderCheck(is_some: false, val: __swift_bridge__$FfiSenderCheck())
        }
    }
}
extension FfiSenderCheck: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiSenderCheck$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiSenderCheck$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiSenderCheck$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiSenderCheck$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiSenderCheck$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiSenderCheck$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiSenderCheck$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiSenderCheck$len(vecPtr)
    }
}
public struct FfiCondition {
    public var field: FfiConditionField
    public var test: FfiTextTest
    public var value: RustString
    public var check: FfiSenderCheck

    public init(field: FfiConditionField,test: FfiTextTest,value: RustString,check: FfiSenderCheck) {
        self.field = field
        self.test = test
        self.value = value
        self.check = check
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiCondition {
        { let val = self; return __swift_bridge__$FfiCondition(field: val.field.intoFfiRepr(), test: val.test.intoFfiRepr(), value: { let rustString = val.value.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), check: val.check.intoFfiRepr()); }()
    }
}
extension __swift_bridge__$FfiCondition {
    @inline(__always)
    func intoSwiftRepr() -> FfiCondition {
        { let val = self; return FfiCondition(field: val.field.intoSwiftRepr(), test: val.test.intoSwiftRepr(), value: RustString(ptr: val.value), check: val.check.intoSwiftRepr()); }()
    }
}
extension __swift_bridge__$Option$FfiCondition {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiCondition> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiCondition>) -> __swift_bridge__$Option$FfiCondition {
        if let v = val {
            return __swift_bridge__$Option$FfiCondition(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiCondition(is_some: false, val: __swift_bridge__$FfiCondition())
        }
    }
}
public enum FfiActionKind {
    case Move
    case MarkRead
    case Star
    case Stop
}
extension FfiActionKind {
    func intoFfiRepr() -> __swift_bridge__$FfiActionKind {
        switch self {
            case FfiActionKind.Move:
                return __swift_bridge__$FfiActionKind(tag: __swift_bridge__$FfiActionKind$Move)
            case FfiActionKind.MarkRead:
                return __swift_bridge__$FfiActionKind(tag: __swift_bridge__$FfiActionKind$MarkRead)
            case FfiActionKind.Star:
                return __swift_bridge__$FfiActionKind(tag: __swift_bridge__$FfiActionKind$Star)
            case FfiActionKind.Stop:
                return __swift_bridge__$FfiActionKind(tag: __swift_bridge__$FfiActionKind$Stop)
        }
    }
}
extension __swift_bridge__$FfiActionKind {
    func intoSwiftRepr() -> FfiActionKind {
        switch self.tag {
            case __swift_bridge__$FfiActionKind$Move:
                return FfiActionKind.Move
            case __swift_bridge__$FfiActionKind$MarkRead:
                return FfiActionKind.MarkRead
            case __swift_bridge__$FfiActionKind$Star:
                return FfiActionKind.Star
            case __swift_bridge__$FfiActionKind$Stop:
                return FfiActionKind.Stop
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiActionKind {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiActionKind> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiActionKind>) -> __swift_bridge__$Option$FfiActionKind {
        if let v = val {
            return __swift_bridge__$Option$FfiActionKind(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiActionKind(is_some: false, val: __swift_bridge__$FfiActionKind())
        }
    }
}
extension FfiActionKind: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiActionKind$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiActionKind$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiActionKind$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiActionKind$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiActionKind$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiActionKind$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiActionKind$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiActionKind$len(vecPtr)
    }
}
public struct FfiRuleAction {
    public var kind: FfiActionKind
    public var mailbox: RustString

    public init(kind: FfiActionKind,mailbox: RustString) {
        self.kind = kind
        self.mailbox = mailbox
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiRuleAction {
        { let val = self; return __swift_bridge__$FfiRuleAction(kind: val.kind.intoFfiRepr(), mailbox: { let rustString = val.mailbox.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); }()
    }
}
extension __swift_bridge__$FfiRuleAction {
    @inline(__always)
    func intoSwiftRepr() -> FfiRuleAction {
        { let val = self; return FfiRuleAction(kind: val.kind.intoSwiftRepr(), mailbox: RustString(ptr: val.mailbox)); }()
    }
}
extension __swift_bridge__$Option$FfiRuleAction {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiRuleAction> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiRuleAction>) -> __swift_bridge__$Option$FfiRuleAction {
        if let v = val {
            return __swift_bridge__$Option$FfiRuleAction(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiRuleAction(is_some: false, val: __swift_bridge__$FfiRuleAction())
        }
    }
}


extension FfiJmapSessionRef {
    public func holds_rules() async throws -> Bool {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultBoolAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$holds_rules>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultBoolAndFfiError$ResultOk: wrapper.cb(.success(rustFnRetVal.payload.ok)) case __swift_bridge__$ResultBoolAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<Bool, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$holds_rules(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$holds_rules(wrapperPtr, onComplete, ptr)
        })
    }
    class CbWrapper$FfiJmapSession$holds_rules {
        var cb: (Result<Bool, Error>) -> ()
    
        public init(cb: @escaping (Result<Bool, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func load_rules() async throws -> FfiRules {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiRulesAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$load_rules>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiRulesAndFfiError$ResultOk: wrapper.cb(.success(FfiRules(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiRulesAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiRules, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$load_rules(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$load_rules(wrapperPtr, onComplete, ptr)
        })
    }
    class CbWrapper$FfiJmapSession$load_rules {
        var cb: (Result<FfiRules, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiRules, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func save_rules(_ base: FfiRulesRef, _ edited: FfiRuleSetBuilderRef) async throws -> FfiRules {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiRulesAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$save_rules>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiRulesAndFfiError$ResultOk: wrapper.cb(.success(FfiRules(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiRulesAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiRules, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$save_rules(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$save_rules(wrapperPtr, onComplete, ptr, base.ptr, edited.ptr)
        })
    }
    class CbWrapper$FfiJmapSession$save_rules {
        var cb: (Result<FfiRules, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiRules, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func use_rules(_ rules: FfiRulesRef) {
        __swift_bridge__$FfiJmapSession$use_rules(ptr, rules.ptr)
    }

    public func clear_rules() {
        __swift_bridge__$FfiJmapSession$clear_rules(ptr)
    }

    public func take_sort_report() -> RustVec<RustString> {
        RustVec(ptr: __swift_bridge__$FfiJmapSession$take_sort_report(ptr))
    }

    public func server_username() -> RustString {
        RustString(ptr: __swift_bridge__$FfiJmapSession$server_username(ptr))
    }

    public func server_account_id() -> RustString {
        RustString(ptr: __swift_bridge__$FfiJmapSession$server_account_id(ptr))
    }
}

public class FfiRules: FfiRulesRefMut {
    var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$FfiRules$_free(ptr)
        }
    }
}
public class FfiRulesRefMut: FfiRulesRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class FfiRulesRef {
    var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension FfiRulesRef {
    public func rules_state() -> FfiRulesState {
        __swift_bridge__$FfiRules$rules_state(ptr).intoSwiftRepr()
    }

    public func rule_count() -> UInt32 {
        __swift_bridge__$FfiRules$rule_count(ptr)
    }

    public func rule_head(_ rule: UInt32) -> FfiRuleHead {
        __swift_bridge__$FfiRules$rule_head(ptr, rule).intoSwiftRepr()
    }

    public func condition_count(_ rule: UInt32) -> UInt32 {
        __swift_bridge__$FfiRules$condition_count(ptr, rule)
    }

    public func condition(_ rule: UInt32, _ index: UInt32) -> FfiCondition {
        __swift_bridge__$FfiRules$condition(ptr, rule, index).intoSwiftRepr()
    }

    public func action_count(_ rule: UInt32) -> UInt32 {
        __swift_bridge__$FfiRules$action_count(ptr, rule)
    }

    public func action(_ rule: UInt32, _ index: UInt32) -> FfiRuleAction {
        __swift_bridge__$FfiRules$action(ptr, rule, index).intoSwiftRepr()
    }
}
extension FfiRules: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiRules$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiRules$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: FfiRules) {
        __swift_bridge__$Vec_FfiRules$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_FfiRules$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (FfiRules(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiRulesRef> {
        let pointer = __swift_bridge__$Vec_FfiRules$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiRulesRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiRulesRefMut> {
        let pointer = __swift_bridge__$Vec_FfiRules$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiRulesRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<FfiRulesRef> {
        UnsafePointer<FfiRulesRef>(OpaquePointer(__swift_bridge__$Vec_FfiRules$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiRules$len(vecPtr)
    }
}


public class FfiRuleSetBuilder: FfiRuleSetBuilderRefMut {
    var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$FfiRuleSetBuilder$_free(ptr)
        }
    }
}
public class FfiRuleSetBuilderRefMut: FfiRuleSetBuilderRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
extension FfiRuleSetBuilderRefMut {
    public func add_rule(_ head: FfiRuleHead) {
        __swift_bridge__$FfiRuleSetBuilder$add_rule(ptr, head.intoFfiRepr())
    }

    public func add_condition(_ condition: FfiCondition) {
        __swift_bridge__$FfiRuleSetBuilder$add_condition(ptr, condition.intoFfiRepr())
    }

    public func add_action(_ action: FfiRuleAction) {
        __swift_bridge__$FfiRuleSetBuilder$add_action(ptr, action.intoFfiRepr())
    }
}
public class FfiRuleSetBuilderRef {
    var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension FfiRuleSetBuilderRef {
    public func builder_problems() -> RustVec<RustString> {
        RustVec(ptr: __swift_bridge__$FfiRuleSetBuilder$builder_problems(ptr))
    }
}
extension FfiRuleSetBuilder: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiRuleSetBuilder$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiRuleSetBuilder$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: FfiRuleSetBuilder) {
        __swift_bridge__$Vec_FfiRuleSetBuilder$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_FfiRuleSetBuilder$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (FfiRuleSetBuilder(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiRuleSetBuilderRef> {
        let pointer = __swift_bridge__$Vec_FfiRuleSetBuilder$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiRuleSetBuilderRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiRuleSetBuilderRefMut> {
        let pointer = __swift_bridge__$Vec_FfiRuleSetBuilder$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiRuleSetBuilderRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<FfiRuleSetBuilderRef> {
        UnsafePointer<FfiRuleSetBuilderRef>(OpaquePointer(__swift_bridge__$Vec_FfiRuleSetBuilder$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiRuleSetBuilder$len(vecPtr)
    }
}



public func ffi_fixture_search() -> FfiSearch {
    FfiSearch(ptr: __swift_bridge__$ffi_fixture_search())
}
public enum FfiSearchOrder {
    case Newest
    case Oldest
    case Relevance
}
extension FfiSearchOrder {
    func intoFfiRepr() -> __swift_bridge__$FfiSearchOrder {
        switch self {
            case FfiSearchOrder.Newest:
                return __swift_bridge__$FfiSearchOrder(tag: __swift_bridge__$FfiSearchOrder$Newest)
            case FfiSearchOrder.Oldest:
                return __swift_bridge__$FfiSearchOrder(tag: __swift_bridge__$FfiSearchOrder$Oldest)
            case FfiSearchOrder.Relevance:
                return __swift_bridge__$FfiSearchOrder(tag: __swift_bridge__$FfiSearchOrder$Relevance)
        }
    }
}
extension __swift_bridge__$FfiSearchOrder {
    func intoSwiftRepr() -> FfiSearchOrder {
        switch self.tag {
            case __swift_bridge__$FfiSearchOrder$Newest:
                return FfiSearchOrder.Newest
            case __swift_bridge__$FfiSearchOrder$Oldest:
                return FfiSearchOrder.Oldest
            case __swift_bridge__$FfiSearchOrder$Relevance:
                return FfiSearchOrder.Relevance
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiSearchOrder {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiSearchOrder> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiSearchOrder>) -> __swift_bridge__$Option$FfiSearchOrder {
        if let v = val {
            return __swift_bridge__$Option$FfiSearchOrder(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiSearchOrder(is_some: false, val: __swift_bridge__$FfiSearchOrder())
        }
    }
}
extension FfiSearchOrder: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiSearchOrder$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiSearchOrder$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiSearchOrder$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiSearchOrder$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiSearchOrder$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiSearchOrder$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiSearchOrder$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiSearchOrder$len(vecPtr)
    }
}
public enum FfiFound {
    case Cache
    case Server
    case Both
}
extension FfiFound {
    func intoFfiRepr() -> __swift_bridge__$FfiFound {
        switch self {
            case FfiFound.Cache:
                return __swift_bridge__$FfiFound(tag: __swift_bridge__$FfiFound$Cache)
            case FfiFound.Server:
                return __swift_bridge__$FfiFound(tag: __swift_bridge__$FfiFound$Server)
            case FfiFound.Both:
                return __swift_bridge__$FfiFound(tag: __swift_bridge__$FfiFound$Both)
        }
    }
}
extension __swift_bridge__$FfiFound {
    func intoSwiftRepr() -> FfiFound {
        switch self.tag {
            case __swift_bridge__$FfiFound$Cache:
                return FfiFound.Cache
            case __swift_bridge__$FfiFound$Server:
                return FfiFound.Server
            case __swift_bridge__$FfiFound$Both:
                return FfiFound.Both
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiFound {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiFound> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiFound>) -> __swift_bridge__$Option$FfiFound {
        if let v = val {
            return __swift_bridge__$Option$FfiFound(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiFound(is_some: false, val: __swift_bridge__$FfiFound())
        }
    }
}
extension FfiFound: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiFound$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiFound$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiFound$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiFound$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiFound$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiFound$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiFound$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiFound$len(vecPtr)
    }
}
public enum FfiServerState {
    case NotAsked
    case Asking
    case Answered
}
extension FfiServerState {
    func intoFfiRepr() -> __swift_bridge__$FfiServerState {
        switch self {
            case FfiServerState.NotAsked:
                return __swift_bridge__$FfiServerState(tag: __swift_bridge__$FfiServerState$NotAsked)
            case FfiServerState.Asking:
                return __swift_bridge__$FfiServerState(tag: __swift_bridge__$FfiServerState$Asking)
            case FfiServerState.Answered:
                return __swift_bridge__$FfiServerState(tag: __swift_bridge__$FfiServerState$Answered)
        }
    }
}
extension __swift_bridge__$FfiServerState {
    func intoSwiftRepr() -> FfiServerState {
        switch self.tag {
            case __swift_bridge__$FfiServerState$NotAsked:
                return FfiServerState.NotAsked
            case __swift_bridge__$FfiServerState$Asking:
                return FfiServerState.Asking
            case __swift_bridge__$FfiServerState$Answered:
                return FfiServerState.Answered
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiServerState {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiServerState> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiServerState>) -> __swift_bridge__$Option$FfiServerState {
        if let v = val {
            return __swift_bridge__$Option$FfiServerState(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiServerState(is_some: false, val: __swift_bridge__$FfiServerState())
        }
    }
}
extension FfiServerState: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiServerState$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiServerState$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiServerState$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiServerState$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiServerState$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiServerState$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiServerState$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiServerState$len(vecPtr)
    }
}
public enum FfiSnippetKind {
    case Text
    case Match
}
extension FfiSnippetKind {
    func intoFfiRepr() -> __swift_bridge__$FfiSnippetKind {
        switch self {
            case FfiSnippetKind.Text:
                return __swift_bridge__$FfiSnippetKind(tag: __swift_bridge__$FfiSnippetKind$Text)
            case FfiSnippetKind.Match:
                return __swift_bridge__$FfiSnippetKind(tag: __swift_bridge__$FfiSnippetKind$Match)
        }
    }
}
extension __swift_bridge__$FfiSnippetKind {
    func intoSwiftRepr() -> FfiSnippetKind {
        switch self.tag {
            case __swift_bridge__$FfiSnippetKind$Text:
                return FfiSnippetKind.Text
            case __swift_bridge__$FfiSnippetKind$Match:
                return FfiSnippetKind.Match
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiSnippetKind {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiSnippetKind> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiSnippetKind>) -> __swift_bridge__$Option$FfiSnippetKind {
        if let v = val {
            return __swift_bridge__$Option$FfiSnippetKind(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiSnippetKind(is_some: false, val: __swift_bridge__$FfiSnippetKind())
        }
    }
}
extension FfiSnippetKind: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiSnippetKind$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiSnippetKind$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiSnippetKind$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiSnippetKind$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiSnippetKind$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiSnippetKind$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiSnippetKind$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiSnippetKind$len(vecPtr)
    }
}
public struct FfiSnippetPart {
    public var text: RustString
    public var kind: FfiSnippetKind

    public init(text: RustString,kind: FfiSnippetKind) {
        self.text = text
        self.kind = kind
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiSnippetPart {
        { let val = self; return __swift_bridge__$FfiSnippetPart(text: { let rustString = val.text.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), kind: val.kind.intoFfiRepr()); }()
    }
}
extension __swift_bridge__$FfiSnippetPart {
    @inline(__always)
    func intoSwiftRepr() -> FfiSnippetPart {
        { let val = self; return FfiSnippetPart(text: RustString(ptr: val.text), kind: val.kind.intoSwiftRepr()); }()
    }
}
extension __swift_bridge__$Option$FfiSnippetPart {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiSnippetPart> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiSnippetPart>) -> __swift_bridge__$Option$FfiSnippetPart {
        if let v = val {
            return __swift_bridge__$Option$FfiSnippetPart(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiSnippetPart(is_some: false, val: __swift_bridge__$FfiSnippetPart())
        }
    }
}
public struct FfiSearchRow {
    public var found: FfiFound
    public var subject_parts: UInt
    public var preview_parts: UInt

    public init(found: FfiFound,subject_parts: UInt,preview_parts: UInt) {
        self.found = found
        self.subject_parts = subject_parts
        self.preview_parts = preview_parts
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiSearchRow {
        { let val = self; return __swift_bridge__$FfiSearchRow(found: val.found.intoFfiRepr(), subject_parts: val.subject_parts, preview_parts: val.preview_parts); }()
    }
}
extension __swift_bridge__$FfiSearchRow {
    @inline(__always)
    func intoSwiftRepr() -> FfiSearchRow {
        { let val = self; return FfiSearchRow(found: val.found.intoSwiftRepr(), subject_parts: val.subject_parts, preview_parts: val.preview_parts); }()
    }
}
extension __swift_bridge__$Option$FfiSearchRow {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiSearchRow> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiSearchRow>) -> __swift_bridge__$Option$FfiSearchRow {
        if let v = val {
            return __swift_bridge__$Option$FfiSearchRow(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiSearchRow(is_some: false, val: __swift_bridge__$FfiSearchRow())
        }
    }
}




extension FfiJmapSessionRef {
    public func search_cache<GenericIntoRustString: IntoRustString>(_ query: GenericIntoRustString, _ order: FfiSearchOrder) async throws -> FfiSearch {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiSearchAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$search_cache>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiSearchAndFfiError$ResultOk: wrapper.cb(.success(FfiSearch(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiSearchAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiSearch, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$search_cache(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$search_cache(wrapperPtr, onComplete, ptr, { let rustString = query.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), order.intoFfiRepr())
        })
    }
    class CbWrapper$FfiJmapSession$search_cache {
        var cb: (Result<FfiSearch, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiSearch, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func search_server(_ search: FfiSearch) async throws -> FfiServerState {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiServerStateAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$search_server>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiServerStateAndFfiError$ResultOk: wrapper.cb(.success(rustFnRetVal.payload.ok.intoSwiftRepr())) case __swift_bridge__$ResultFfiServerStateAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiServerState, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$search_server(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$search_server(wrapperPtr, onComplete, ptr, {search.isOwned = false; return search.ptr;}())
        })
    }
    class CbWrapper$FfiJmapSession$search_server {
        var cb: (Result<FfiServerState, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiServerState, Error>) -> ()) {
            self.cb = cb
        }
    }
}

public class FfiSearch: FfiSearchRefMut {
    var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$FfiSearch$_free(ptr)
        }
    }
}
public class FfiSearchRefMut: FfiSearchRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class FfiSearchRef {
    var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension FfiSearchRef {
    public func handle() -> FfiSearch {
        FfiSearch(ptr: __swift_bridge__$FfiSearch$handle(ptr))
    }

    public func accounts_to_ask<GenericIntoRustString: IntoRustString>(_ accounts: RustVec<GenericIntoRustString>) -> RustVec<RustString> {
        RustVec(ptr: __swift_bridge__$FfiSearch$accounts_to_ask(ptr, { let val = accounts; val.isOwned = false; return val.ptr }()))
    }

    public func more_accounts() -> RustVec<RustString> {
        RustVec(ptr: __swift_bridge__$FfiSearch$more_accounts(ptr))
    }

    public func suggestion() -> RustString {
        RustString(ptr: __swift_bridge__$FfiSearch$suggestion(ptr))
    }

    public func server_state() -> FfiServerState {
        __swift_bridge__$FfiSearch$server_state(ptr).intoSwiftRepr()
    }

    public func failure_count() -> UInt {
        __swift_bridge__$FfiSearch$failure_count(ptr)
    }

    public func failure_account_at(_ index: UInt) -> RustString {
        RustString(ptr: __swift_bridge__$FfiSearch$failure_account_at(ptr, index))
    }

    public func failure_response_at(_ index: UInt) -> FfiResponse {
        __swift_bridge__$FfiSearch$failure_response_at(ptr, index).intoSwiftRepr()
    }

    public func rows() -> FfiSearchRows {
        FfiSearchRows(ptr: __swift_bridge__$FfiSearch$rows(ptr))
    }
}
extension FfiSearch: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiSearch$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiSearch$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: FfiSearch) {
        __swift_bridge__$Vec_FfiSearch$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_FfiSearch$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (FfiSearch(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiSearchRef> {
        let pointer = __swift_bridge__$Vec_FfiSearch$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiSearchRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiSearchRefMut> {
        let pointer = __swift_bridge__$Vec_FfiSearch$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiSearchRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<FfiSearchRef> {
        UnsafePointer<FfiSearchRef>(OpaquePointer(__swift_bridge__$Vec_FfiSearch$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiSearch$len(vecPtr)
    }
}


public class FfiSearchRows: FfiSearchRowsRefMut {
    var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$FfiSearchRows$_free(ptr)
        }
    }
}
public class FfiSearchRowsRefMut: FfiSearchRowsRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class FfiSearchRowsRef {
    var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension FfiSearchRowsRef {
    public func row_count() -> UInt {
        __swift_bridge__$FfiSearchRows$row_count(ptr)
    }

    public func emails() -> FfiMessageList {
        FfiMessageList(ptr: __swift_bridge__$FfiSearchRows$emails(ptr))
    }

    public func row_at(_ index: UInt) -> Optional<FfiSearchRow> {
        __swift_bridge__$FfiSearchRows$row_at(ptr, index).intoSwiftRepr()
    }

    public func subject_part_at(_ index: UInt, _ part: UInt) -> Optional<FfiSnippetPart> {
        __swift_bridge__$FfiSearchRows$subject_part_at(ptr, index, part).intoSwiftRepr()
    }

    public func preview_part_at(_ index: UInt, _ part: UInt) -> Optional<FfiSnippetPart> {
        __swift_bridge__$FfiSearchRows$preview_part_at(ptr, index, part).intoSwiftRepr()
    }
}
extension FfiSearchRows: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiSearchRows$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiSearchRows$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: FfiSearchRows) {
        __swift_bridge__$Vec_FfiSearchRows$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_FfiSearchRows$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (FfiSearchRows(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiSearchRowsRef> {
        let pointer = __swift_bridge__$Vec_FfiSearchRows$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiSearchRowsRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiSearchRowsRefMut> {
        let pointer = __swift_bridge__$Vec_FfiSearchRows$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiSearchRowsRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<FfiSearchRowsRef> {
        UnsafePointer<FfiSearchRowsRef>(OpaquePointer(__swift_bridge__$Vec_FfiSearchRows$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiSearchRows$len(vecPtr)
    }
}



public func ffi_setup_verify<GenericIntoRustString: IntoRustString>(_ jmap_url: GenericIntoRustString, _ username: GenericIntoRustString, _ token: GenericIntoRustString) async throws -> FfiVerifiedAccount {
    func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiVerifiedAccountAndFfiError) {
        let wrapper = Unmanaged<CbWrapper$ffi_setup_verify>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
        switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiVerifiedAccountAndFfiError$ResultOk: wrapper.cb(.success(FfiVerifiedAccount(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiVerifiedAccountAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
    }

    return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiVerifiedAccount, Error>) in
        let callback = { rustFnRetVal in
            continuation.resume(with: rustFnRetVal)
        }

        let wrapper = CbWrapper$ffi_setup_verify(cb: callback)
        let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

        __swift_bridge__$ffi_setup_verify(wrapperPtr, onComplete, { let rustString = jmap_url.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = username.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = token.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
    })
}
class CbWrapper$ffi_setup_verify {
    var cb: (Result<FfiVerifiedAccount, Error>) -> ()

    public init(cb: @escaping (Result<FfiVerifiedAccount, Error>) -> ()) {
        self.cb = cb
    }
}
public func ffi_setup_verify_oauth<GenericIntoRustString: IntoRustString>(_ jmap_url: GenericIntoRustString, _ grant: FfiOAuthGrant, _ access_token: GenericIntoRustString, _ refresh_token: GenericIntoRustString) async throws -> FfiVerifiedAccount {
    func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiVerifiedAccountAndFfiError) {
        let wrapper = Unmanaged<CbWrapper$ffi_setup_verify_oauth>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
        switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiVerifiedAccountAndFfiError$ResultOk: wrapper.cb(.success(FfiVerifiedAccount(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiVerifiedAccountAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
    }

    return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiVerifiedAccount, Error>) in
        let callback = { rustFnRetVal in
            continuation.resume(with: rustFnRetVal)
        }

        let wrapper = CbWrapper$ffi_setup_verify_oauth(cb: callback)
        let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

        __swift_bridge__$ffi_setup_verify_oauth(wrapperPtr, onComplete, { let rustString = jmap_url.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), grant.intoFfiRepr(), { let rustString = access_token.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = refresh_token.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
    })
}
class CbWrapper$ffi_setup_verify_oauth {
    var cb: (Result<FfiVerifiedAccount, Error>) -> ()

    public init(cb: @escaping (Result<FfiVerifiedAccount, Error>) -> ()) {
        self.cb = cb
    }
}
public func ffi_setup_save<GenericIntoRustString: IntoRustString>(_ account: FfiVerifiedAccountRef, _ label: GenericIntoRustString, _ addresses: GenericIntoRustString) throws -> FfiSavedAccount {
    try { let val = __swift_bridge__$ffi_setup_save(account.ptr, { let rustString = label.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = addresses.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); switch val.tag { case __swift_bridge__$ResultFfiSavedAccountAndFfiError$ResultOk: return val.payload.ok.intoSwiftRepr() case __swift_bridge__$ResultFfiSavedAccountAndFfiError$ResultErr: throw val.payload.err.intoSwiftRepr() default: fatalError() } }()
}
public func ffi_fixture_echo_oauth_grant(_ value: FfiOAuthGrant) -> FfiOAuthGrant {
    __swift_bridge__$ffi_fixture_echo_oauth_grant(value.intoFfiRepr()).intoSwiftRepr()
}
public func ffi_remove_account<GenericIntoRustString: IntoRustString>(_ account_id: GenericIntoRustString) async throws -> FfiRemoval {
    func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiRemovalAndFfiError) {
        let wrapper = Unmanaged<CbWrapper$ffi_remove_account>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
        switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiRemovalAndFfiError$ResultOk: wrapper.cb(.success(rustFnRetVal.payload.ok.intoSwiftRepr())) case __swift_bridge__$ResultFfiRemovalAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
    }

    return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiRemoval, Error>) in
        let callback = { rustFnRetVal in
            continuation.resume(with: rustFnRetVal)
        }

        let wrapper = CbWrapper$ffi_remove_account(cb: callback)
        let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

        __swift_bridge__$ffi_remove_account(wrapperPtr, onComplete, { let rustString = account_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
    })
}
class CbWrapper$ffi_remove_account {
    var cb: (Result<FfiRemoval, Error>) -> ()

    public init(cb: @escaping (Result<FfiRemoval, Error>) -> ()) {
        self.cb = cb
    }
}
public func ffi_finish_removals() async throws -> FfiRemoval {
    func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiRemovalAndFfiError) {
        let wrapper = Unmanaged<CbWrapper$ffi_finish_removals>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
        switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiRemovalAndFfiError$ResultOk: wrapper.cb(.success(rustFnRetVal.payload.ok.intoSwiftRepr())) case __swift_bridge__$ResultFfiRemovalAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
    }

    return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiRemoval, Error>) in
        let callback = { rustFnRetVal in
            continuation.resume(with: rustFnRetVal)
        }

        let wrapper = CbWrapper$ffi_finish_removals(cb: callback)
        let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

        __swift_bridge__$ffi_finish_removals(wrapperPtr, onComplete)
    })
}
class CbWrapper$ffi_finish_removals {
    var cb: (Result<FfiRemoval, Error>) -> ()

    public init(cb: @escaping (Result<FfiRemoval, Error>) -> ()) {
        self.cb = cb
    }
}
public func ffi_confirm_mailbox<GenericIntoRustString: IntoRustString>(_ account_id: GenericIntoRustString, _ confirmation_id: GenericIntoRustString) throws -> FfiSavedAccount {
    try { let val = __swift_bridge__$ffi_confirm_mailbox({ let rustString = account_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = confirmation_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); switch val.tag { case __swift_bridge__$ResultFfiSavedAccountAndFfiError$ResultOk: return val.payload.ok.intoSwiftRepr() case __swift_bridge__$ResultFfiSavedAccountAndFfiError$ResultErr: throw val.payload.err.intoSwiftRepr() default: fatalError() } }()
}
public func ffi_fixture_echo_removal(_ value: FfiRemoval) -> FfiRemoval {
    __swift_bridge__$ffi_fixture_echo_removal(value.intoFfiRepr()).intoSwiftRepr()
}
public func ffi_reauth_verify<GenericIntoRustString: IntoRustString>(_ account_id: GenericIntoRustString, _ grant: FfiOAuthGrant, _ access_token: GenericIntoRustString, _ refresh_token: GenericIntoRustString) async throws -> FfiVerifiedReauth {
    func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiVerifiedReauthAndFfiError) {
        let wrapper = Unmanaged<CbWrapper$ffi_reauth_verify>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
        switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiVerifiedReauthAndFfiError$ResultOk: wrapper.cb(.success(FfiVerifiedReauth(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiVerifiedReauthAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
    }

    return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiVerifiedReauth, Error>) in
        let callback = { rustFnRetVal in
            continuation.resume(with: rustFnRetVal)
        }

        let wrapper = CbWrapper$ffi_reauth_verify(cb: callback)
        let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

        __swift_bridge__$ffi_reauth_verify(wrapperPtr, onComplete, { let rustString = account_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), grant.intoFfiRepr(), { let rustString = access_token.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = refresh_token.intoRustString(); rustString.isOwned = false; return rustString.ptr }())
    })
}
class CbWrapper$ffi_reauth_verify {
    var cb: (Result<FfiVerifiedReauth, Error>) -> ()

    public init(cb: @escaping (Result<FfiVerifiedReauth, Error>) -> ()) {
        self.cb = cb
    }
}
public func ffi_reauth_confirm(_ reauth: FfiVerifiedReauthRef) -> FfiVerifiedReauth {
    FfiVerifiedReauth(ptr: __swift_bridge__$ffi_reauth_confirm(reauth.ptr))
}
public func ffi_reauth_save(_ reauth: FfiVerifiedReauthRef) throws -> FfiSavedAccount {
    try { let val = __swift_bridge__$ffi_reauth_save(reauth.ptr); switch val.tag { case __swift_bridge__$ResultFfiSavedAccountAndFfiError$ResultOk: return val.payload.ok.intoSwiftRepr() case __swift_bridge__$ResultFfiSavedAccountAndFfiError$ResultErr: throw val.payload.err.intoSwiftRepr() default: fatalError() } }()
}
public struct FfiOAuthGrant {
    public var issuer: RustString
    public var client_id: RustString
    public var resource: RustString
    public var token_endpoint: RustString
    public var scope: RustString

    public init(issuer: RustString,client_id: RustString,resource: RustString,token_endpoint: RustString,scope: RustString) {
        self.issuer = issuer
        self.client_id = client_id
        self.resource = resource
        self.token_endpoint = token_endpoint
        self.scope = scope
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiOAuthGrant {
        { let val = self; return __swift_bridge__$FfiOAuthGrant(issuer: { let rustString = val.issuer.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), client_id: { let rustString = val.client_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), resource: { let rustString = val.resource.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), token_endpoint: { let rustString = val.token_endpoint.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), scope: { let rustString = val.scope.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); }()
    }
}
extension __swift_bridge__$FfiOAuthGrant {
    @inline(__always)
    func intoSwiftRepr() -> FfiOAuthGrant {
        { let val = self; return FfiOAuthGrant(issuer: RustString(ptr: val.issuer), client_id: RustString(ptr: val.client_id), resource: RustString(ptr: val.resource), token_endpoint: RustString(ptr: val.token_endpoint), scope: RustString(ptr: val.scope)); }()
    }
}
extension __swift_bridge__$Option$FfiOAuthGrant {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiOAuthGrant> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiOAuthGrant>) -> __swift_bridge__$Option$FfiOAuthGrant {
        if let v = val {
            return __swift_bridge__$Option$FfiOAuthGrant(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiOAuthGrant(is_some: false, val: __swift_bridge__$FfiOAuthGrant())
        }
    }
}
public struct FfiSavedAccount {
    public var account_id: RustString

    public init(account_id: RustString) {
        self.account_id = account_id
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiSavedAccount {
        { let val = self; return __swift_bridge__$FfiSavedAccount(account_id: { let rustString = val.account_id.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); }()
    }
}
extension __swift_bridge__$FfiSavedAccount {
    @inline(__always)
    func intoSwiftRepr() -> FfiSavedAccount {
        { let val = self; return FfiSavedAccount(account_id: RustString(ptr: val.account_id)); }()
    }
}
extension __swift_bridge__$Option$FfiSavedAccount {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiSavedAccount> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiSavedAccount>) -> __swift_bridge__$Option$FfiSavedAccount {
        if let v = val {
            return __swift_bridge__$Option$FfiSavedAccount(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiSavedAccount(is_some: false, val: __swift_bridge__$FfiSavedAccount())
        }
    }
}

public class FfiVerifiedAccount: FfiVerifiedAccountRefMut {
    var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$FfiVerifiedAccount$_free(ptr)
        }
    }
}
public class FfiVerifiedAccountRefMut: FfiVerifiedAccountRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class FfiVerifiedAccountRef {
    var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension FfiVerifiedAccountRef {
    public func username() -> RustString {
        RustString(ptr: __swift_bridge__$FfiVerifiedAccount$username(ptr))
    }

    public func addresses() -> RustVec<RustString> {
        RustVec(ptr: __swift_bridge__$FfiVerifiedAccount$addresses(ptr))
    }
}
extension FfiVerifiedAccount: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiVerifiedAccount$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiVerifiedAccount$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: FfiVerifiedAccount) {
        __swift_bridge__$Vec_FfiVerifiedAccount$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_FfiVerifiedAccount$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (FfiVerifiedAccount(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiVerifiedAccountRef> {
        let pointer = __swift_bridge__$Vec_FfiVerifiedAccount$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiVerifiedAccountRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiVerifiedAccountRefMut> {
        let pointer = __swift_bridge__$Vec_FfiVerifiedAccount$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiVerifiedAccountRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<FfiVerifiedAccountRef> {
        UnsafePointer<FfiVerifiedAccountRef>(OpaquePointer(__swift_bridge__$Vec_FfiVerifiedAccount$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiVerifiedAccount$len(vecPtr)
    }
}

public enum FfiRemoval {
    case Done
    case CleanupPending
}
extension FfiRemoval {
    func intoFfiRepr() -> __swift_bridge__$FfiRemoval {
        switch self {
            case FfiRemoval.Done:
                return __swift_bridge__$FfiRemoval(tag: __swift_bridge__$FfiRemoval$Done)
            case FfiRemoval.CleanupPending:
                return __swift_bridge__$FfiRemoval(tag: __swift_bridge__$FfiRemoval$CleanupPending)
        }
    }
}
extension __swift_bridge__$FfiRemoval {
    func intoSwiftRepr() -> FfiRemoval {
        switch self.tag {
            case __swift_bridge__$FfiRemoval$Done:
                return FfiRemoval.Done
            case __swift_bridge__$FfiRemoval$CleanupPending:
                return FfiRemoval.CleanupPending
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiRemoval {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiRemoval> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiRemoval>) -> __swift_bridge__$Option$FfiRemoval {
        if let v = val {
            return __swift_bridge__$Option$FfiRemoval(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiRemoval(is_some: false, val: __swift_bridge__$FfiRemoval())
        }
    }
}
extension FfiRemoval: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiRemoval$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiRemoval$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiRemoval$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiRemoval$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiRemoval$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiRemoval$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiRemoval$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiRemoval$len(vecPtr)
    }
}

public class FfiVerifiedReauth: FfiVerifiedReauthRefMut {
    var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$FfiVerifiedReauth$_free(ptr)
        }
    }
}
public class FfiVerifiedReauthRefMut: FfiVerifiedReauthRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class FfiVerifiedReauthRef {
    var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension FfiVerifiedReauthRef {
    public func question() -> Optional<RustString> {
        { let val = __swift_bridge__$FfiVerifiedReauth$question(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }
}
extension FfiVerifiedReauth: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiVerifiedReauth$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiVerifiedReauth$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: FfiVerifiedReauth) {
        __swift_bridge__$Vec_FfiVerifiedReauth$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_FfiVerifiedReauth$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (FfiVerifiedReauth(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiVerifiedReauthRef> {
        let pointer = __swift_bridge__$Vec_FfiVerifiedReauth$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiVerifiedReauthRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiVerifiedReauthRefMut> {
        let pointer = __swift_bridge__$Vec_FfiVerifiedReauth$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiVerifiedReauthRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<FfiVerifiedReauthRef> {
        UnsafePointer<FfiVerifiedReauthRef>(OpaquePointer(__swift_bridge__$Vec_FfiVerifiedReauth$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiVerifiedReauth$len(vecPtr)
    }
}



public func ffi_trust_level<GenericIntoRustString: IntoRustString>(_ list: GenericIntoRustString, _ from: GenericIntoRustString) -> FfiTrustLevel {
    __swift_bridge__$ffi_trust_level({ let rustString = list.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = from.intoRustString(); rustString.isOwned = false; return rustString.ptr }()).intoSwiftRepr()
}
public func ffi_trust_set<GenericIntoRustString: IntoRustString>(_ list: GenericIntoRustString, _ address: GenericIntoRustString, _ level: FfiTrustLevel) -> RustString {
    RustString(ptr: __swift_bridge__$ffi_trust_set({ let rustString = list.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = address.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), level.intoFfiRepr()))
}
public func ffi_trust_addresses<GenericIntoRustString: IntoRustString>(_ list: GenericIntoRustString) -> RustVec<RustString> {
    RustVec(ptr: __swift_bridge__$ffi_trust_addresses({ let rustString = list.intoRustString(); rustString.isOwned = false; return rustString.ptr }()))
}
public func ffi_sender_of<GenericIntoRustString: IntoRustString>(_ from: GenericIntoRustString) -> Optional<RustString> {
    { let val = __swift_bridge__$ffi_sender_of({ let rustString = from.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val != nil { return RustString(ptr: val!) } else { return nil } }()
}
public enum FfiTrustLevel {
    case NotTrusted
    case Original
    case OriginalAndRemote
}
extension FfiTrustLevel {
    func intoFfiRepr() -> __swift_bridge__$FfiTrustLevel {
        switch self {
            case FfiTrustLevel.NotTrusted:
                return __swift_bridge__$FfiTrustLevel(tag: __swift_bridge__$FfiTrustLevel$NotTrusted)
            case FfiTrustLevel.Original:
                return __swift_bridge__$FfiTrustLevel(tag: __swift_bridge__$FfiTrustLevel$Original)
            case FfiTrustLevel.OriginalAndRemote:
                return __swift_bridge__$FfiTrustLevel(tag: __swift_bridge__$FfiTrustLevel$OriginalAndRemote)
        }
    }
}
extension __swift_bridge__$FfiTrustLevel {
    func intoSwiftRepr() -> FfiTrustLevel {
        switch self.tag {
            case __swift_bridge__$FfiTrustLevel$NotTrusted:
                return FfiTrustLevel.NotTrusted
            case __swift_bridge__$FfiTrustLevel$Original:
                return FfiTrustLevel.Original
            case __swift_bridge__$FfiTrustLevel$OriginalAndRemote:
                return FfiTrustLevel.OriginalAndRemote
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiTrustLevel {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiTrustLevel> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiTrustLevel>) -> __swift_bridge__$Option$FfiTrustLevel {
        if let v = val {
            return __swift_bridge__$Option$FfiTrustLevel(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiTrustLevel(is_some: false, val: __swift_bridge__$FfiTrustLevel())
        }
    }
}
extension FfiTrustLevel: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiTrustLevel$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiTrustLevel$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiTrustLevel$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiTrustLevel$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiTrustLevel$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiTrustLevel$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiTrustLevel$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiTrustLevel$len(vecPtr)
    }
}
public enum FfiTrustDecision {
    case NotTrusted
    case ShowOriginal
    case ShowWithRemote
    case Ask(why: RustString)
}
extension FfiTrustDecision {
    func intoFfiRepr() -> __swift_bridge__$FfiTrustDecision {
        switch self {
            case FfiTrustDecision.NotTrusted:
                return {var val = __swift_bridge__$FfiTrustDecision(); val.tag = __swift_bridge__$FfiTrustDecision$NotTrusted; return val }()
            case FfiTrustDecision.ShowOriginal:
                return {var val = __swift_bridge__$FfiTrustDecision(); val.tag = __swift_bridge__$FfiTrustDecision$ShowOriginal; return val }()
            case FfiTrustDecision.ShowWithRemote:
                return {var val = __swift_bridge__$FfiTrustDecision(); val.tag = __swift_bridge__$FfiTrustDecision$ShowWithRemote; return val }()
            case FfiTrustDecision.Ask(let why):
                return __swift_bridge__$FfiTrustDecision(tag: __swift_bridge__$FfiTrustDecision$Ask, payload: __swift_bridge__$FfiTrustDecisionFields(Ask: __swift_bridge__$FfiTrustDecision$FieldOfAsk(why: { let rustString = why.intoRustString(); rustString.isOwned = false; return rustString.ptr }())))
        }
    }
}
extension __swift_bridge__$FfiTrustDecision {
    func intoSwiftRepr() -> FfiTrustDecision {
        switch self.tag {
            case __swift_bridge__$FfiTrustDecision$NotTrusted:
                return FfiTrustDecision.NotTrusted
            case __swift_bridge__$FfiTrustDecision$ShowOriginal:
                return FfiTrustDecision.ShowOriginal
            case __swift_bridge__$FfiTrustDecision$ShowWithRemote:
                return FfiTrustDecision.ShowWithRemote
            case __swift_bridge__$FfiTrustDecision$Ask:
                return FfiTrustDecision.Ask(why: RustString(ptr: self.payload.Ask.why))
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiTrustDecision {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiTrustDecision> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiTrustDecision>) -> __swift_bridge__$Option$FfiTrustDecision {
        if let v = val {
            return __swift_bridge__$Option$FfiTrustDecision(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiTrustDecision(is_some: false, val: __swift_bridge__$FfiTrustDecision())
        }
    }
}


extension FfiOriginalRef {
    public func trust_decision<GenericIntoRustString: IntoRustString>(_ list: GenericIntoRustString) -> FfiTrustDecision {
        __swift_bridge__$FfiOriginal$trust_decision(ptr, { let rustString = list.intoRustString(); rustString.isOwned = false; return rustString.ptr }()).intoSwiftRepr()
    }
}


public func ffi_fixture_vacation() -> FfiVacation {
    FfiVacation(ptr: __swift_bridge__$ffi_fixture_vacation())
}
public enum FfiAutoReply {
    case On
    case Off
}
extension FfiAutoReply {
    func intoFfiRepr() -> __swift_bridge__$FfiAutoReply {
        switch self {
            case FfiAutoReply.On:
                return __swift_bridge__$FfiAutoReply(tag: __swift_bridge__$FfiAutoReply$On)
            case FfiAutoReply.Off:
                return __swift_bridge__$FfiAutoReply(tag: __swift_bridge__$FfiAutoReply$Off)
        }
    }
}
extension __swift_bridge__$FfiAutoReply {
    func intoSwiftRepr() -> FfiAutoReply {
        switch self.tag {
            case __swift_bridge__$FfiAutoReply$On:
                return FfiAutoReply.On
            case __swift_bridge__$FfiAutoReply$Off:
                return FfiAutoReply.Off
            default:
                fatalError("Unreachable")
        }
    }
}
extension __swift_bridge__$Option$FfiAutoReply {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiAutoReply> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }
    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiAutoReply>) -> __swift_bridge__$Option$FfiAutoReply {
        if let v = val {
            return __swift_bridge__$Option$FfiAutoReply(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiAutoReply(is_some: false, val: __swift_bridge__$FfiAutoReply())
        }
    }
}
extension FfiAutoReply: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiAutoReply$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiAutoReply$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Self) {
        __swift_bridge__$Vec_FfiAutoReply$push(vecPtr, value.intoFfiRepr())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiAutoReply$pop(vecPtr)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiAutoReply$get(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<Self> {
        let maybeEnum = __swift_bridge__$Vec_FfiAutoReply$get_mut(vecPtr, index)
        return maybeEnum.intoSwiftRepr()
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<Self> {
        UnsafePointer<Self>(OpaquePointer(__swift_bridge__$Vec_FfiAutoReply$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiAutoReply$len(vecPtr)
    }
}
public struct FfiVacationForm {
    public var reply: FfiAutoReply
    public var from: RustString
    public var back: RustString
    public var subject: RustString
    public var text: RustString

    public init(reply: FfiAutoReply,from: RustString,back: RustString,subject: RustString,text: RustString) {
        self.reply = reply
        self.from = from
        self.back = back
        self.subject = subject
        self.text = text
    }

    @inline(__always)
    func intoFfiRepr() -> __swift_bridge__$FfiVacationForm {
        { let val = self; return __swift_bridge__$FfiVacationForm(reply: val.reply.intoFfiRepr(), from: { let rustString = val.from.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), back: { let rustString = val.back.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), subject: { let rustString = val.subject.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), text: { let rustString = val.text.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); }()
    }
}
extension __swift_bridge__$FfiVacationForm {
    @inline(__always)
    func intoSwiftRepr() -> FfiVacationForm {
        { let val = self; return FfiVacationForm(reply: val.reply.intoSwiftRepr(), from: RustString(ptr: val.from), back: RustString(ptr: val.back), subject: RustString(ptr: val.subject), text: RustString(ptr: val.text)); }()
    }
}
extension __swift_bridge__$Option$FfiVacationForm {
    @inline(__always)
    func intoSwiftRepr() -> Optional<FfiVacationForm> {
        if self.is_some {
            return self.val.intoSwiftRepr()
        } else {
            return nil
        }
    }

    @inline(__always)
    static func fromSwiftRepr(_ val: Optional<FfiVacationForm>) -> __swift_bridge__$Option$FfiVacationForm {
        if let v = val {
            return __swift_bridge__$Option$FfiVacationForm(is_some: true, val: v.intoFfiRepr())
        } else {
            return __swift_bridge__$Option$FfiVacationForm(is_some: false, val: __swift_bridge__$FfiVacationForm())
        }
    }
}


extension FfiJmapSessionRef {
    public func vacation() async throws -> FfiVacation {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiVacationAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$vacation>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiVacationAndFfiError$ResultOk: wrapper.cb(.success(FfiVacation(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiVacationAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiVacation, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$vacation(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$vacation(wrapperPtr, onComplete, ptr)
        })
    }
    class CbWrapper$FfiJmapSession$vacation {
        var cb: (Result<FfiVacation, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiVacation, Error>) -> ()) {
            self.cb = cb
        }
    }

    public func save_vacation(_ vacation: FfiVacation) async throws -> FfiVacation {
        func onComplete(cbWrapperPtr: UnsafeMutableRawPointer?, rustFnRetVal: __swift_bridge__$ResultFfiVacationAndFfiError) {
            let wrapper = Unmanaged<CbWrapper$FfiJmapSession$save_vacation>.fromOpaque(cbWrapperPtr!).takeRetainedValue()
            switch rustFnRetVal.tag { case __swift_bridge__$ResultFfiVacationAndFfiError$ResultOk: wrapper.cb(.success(FfiVacation(ptr: rustFnRetVal.payload.ok))) case __swift_bridge__$ResultFfiVacationAndFfiError$ResultErr: wrapper.cb(.failure(rustFnRetVal.payload.err.intoSwiftRepr())) default: fatalError() }
        }

        return try await withCheckedThrowingContinuation({ (continuation: CheckedContinuation<FfiVacation, Error>) in
            let callback = { rustFnRetVal in
                continuation.resume(with: rustFnRetVal)
            }

            let wrapper = CbWrapper$FfiJmapSession$save_vacation(cb: callback)
            let wrapperPtr = Unmanaged.passRetained(wrapper).toOpaque()

            __swift_bridge__$FfiJmapSession$save_vacation(wrapperPtr, onComplete, ptr, {vacation.isOwned = false; return vacation.ptr;}())
        })
    }
    class CbWrapper$FfiJmapSession$save_vacation {
        var cb: (Result<FfiVacation, Error>) -> ()
    
        public init(cb: @escaping (Result<FfiVacation, Error>) -> ()) {
            self.cb = cb
        }
    }
}

public class FfiVacation: FfiVacationRefMut {
    var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$FfiVacation$_free(ptr)
        }
    }
}
public class FfiVacationRefMut: FfiVacationRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class FfiVacationRef {
    var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension FfiVacationRef {
    public func vacation_form() -> Optional<FfiVacationForm> {
        __swift_bridge__$FfiVacation$vacation_form(ptr).intoSwiftRepr()
    }

    public func vacation_summary() -> Optional<RustString> {
        { let val = __swift_bridge__$FfiVacation$vacation_summary(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }

    public func vacation_edited(_ form: FfiVacationForm) throws -> FfiVacation {
        try { let val = __swift_bridge__$FfiVacation$vacation_edited(ptr, form.intoFfiRepr()); switch val.tag { case __swift_bridge__$ResultFfiVacationAndFfiError$ResultOk: return FfiVacation(ptr: val.payload.ok) case __swift_bridge__$ResultFfiVacationAndFfiError$ResultErr: throw val.payload.err.intoSwiftRepr() default: fatalError() } }()
    }
}
extension FfiVacation: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FfiVacation$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FfiVacation$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: FfiVacation) {
        __swift_bridge__$Vec_FfiVacation$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_FfiVacation$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (FfiVacation(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiVacationRef> {
        let pointer = __swift_bridge__$Vec_FfiVacation$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiVacationRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FfiVacationRefMut> {
        let pointer = __swift_bridge__$Vec_FfiVacation$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FfiVacationRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<FfiVacationRef> {
        UnsafePointer<FfiVacationRef>(OpaquePointer(__swift_bridge__$Vec_FfiVacation$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FfiVacation$len(vecPtr)
    }
}



