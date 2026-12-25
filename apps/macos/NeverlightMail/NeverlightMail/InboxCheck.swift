import Foundation

/// The notification extension's own check (#365): a push says only that mail
/// was delivered, so the extension asks the account's server whether any of
/// it is new, unread Inbox mail. New Inbox mail gets a banner that sounds;
/// mail the server filed elsewhere, and a check that couldn't be made, get a
/// passive one (no sound, listed only). One request, made with the credential
/// the app shared (`PushCheck`), never renewed here.
enum InboxCheck {
    enum Level: Equatable, Sendable {
        /// Sound and banner: new Inbox mail.
        case active
        /// Listed in Notification Center only.
        case passive
    }

    /// What a check that couldn't be made does (#365 step 3, the user's
    /// choice; silent unless they choose otherwise).
    enum WhenUnchecked: String, Codable, CaseIterable, Sendable {
        /// Never ping for nothing.
        case silent
        /// Never miss mail: as before the check.
        case sound
    }

    enum Outcome: Equatable, Sendable {
        case newInboxMail(Int)
        /// Delivered elsewhere, already read, or already announced.
        case nothingNew
        case couldNotCheck(String)

        func level(_ unchecked: WhenUnchecked) -> Level {
            switch self {
            case .newInboxMail: .active
            case .nothingNew: .passive
            case .couldNotCheck: unchecked == .sound ? .active : .passive
            }
        }

        var logText: String {
            switch self {
            case .newInboxMail(let count): "new Inbox mail (\(count))"
            case .nothingNew: "nothing new in the Inbox"
            case .couldNotCheck(let why): "couldn't check: \(why)"
            }
        }
    }

    /// What the extension remembers per account between pushes.
    struct Seen: Codable, Equatable, Sendable {
        /// Mail received after this (less `slack`) is looked at.
        var after: Date
        /// The last ones announced, newest last: never announced twice.
        var announced: [String]
    }

    struct Found: Equatable, Sendable {
        let id: String
        let receivedAt: Date
    }

    /// A message's `receivedAt` can trail the last one seen by a little.
    static let slack: TimeInterval = 60
    /// With nothing seen yet, how far back to look.
    static let firstLook: TimeInterval = 600
    static let remembered = 50

    /// How the extension fetches: the response's body and HTTP status, or why not.
    typealias Fetch = (URLRequest) -> Result<(Data, Int), Failure>

    struct Failure: Error, Equatable, Sendable {
        let reason: String
    }

    /// Check each account a new-mail notice names, by the id it names.
    /// `checks` and `seen` go by the app's id. An account that can't be told
    /// for sure isn't asked about, and leaves nothing in `seen`.
    static func each(
        _ notice: PushNotice, of accounts: PushedAccounts, checks: [String: PushCheck], seen: inout [String: Seen],
        now: Date, fetch: Fetch
    ) -> [(serverId: String, outcome: Outcome)] {
        let outcomes = notice.accounts.map { serverId -> (serverId: String, outcome: Outcome) in
            switch accounts.source(serverId) {
            case .account(let id):
                // One shared before the account's id on its server changed is no use.
                let check = checks[id].flatMap { $0.accountId == serverId ? $0 : nil }
                let (outcome, kept) = run(check, seen: seen[id], now: now, fetch: fetch)
                if let kept { seen[id] = kept }
                return (serverId, outcome)
            case .unknown:
                return (serverId, .couldNotCheck("nothing shared for this account"))
            case .unclear:
                return (serverId, .couldNotCheck("more than one account could have sent it"))
            }
        }
        // Of accounts since removed, or kept by the server's id (up to v0.9.2).
        if !accounts.byId.isEmpty { seen = seen.filter { accounts.byId[$0.key] != nil } }
        return outcomes
    }

    /// Check one account; the `Seen` to keep when it was checked.
    static func run(_ check: PushCheck?, seen: Seen?, now: Date, fetch: Fetch) -> (Outcome, Seen?) {
        guard let check else { return (.couldNotCheck("nothing shared for this account"), nil) }
        if let until = check.validUntil, until <= now { return (.couldNotCheck("the access token expired"), nil) }
        guard let request = request(check, since: since(seen, now: now)) else {
            return (.couldNotCheck("not an https server"), nil)
        }
        let found: [Found]
        switch fetch(request) {
        case .failure(let failure):
            return (.couldNotCheck(failure.reason), nil)
        case .success((_, let status)) where status != 200:
            return (.couldNotCheck("HTTP \(status)"), nil)
        case .success((let body, _)):
            do {
                found = try Self.found(in: body)
            } catch let failure as Failure {
                return (.couldNotCheck(failure.reason), nil)
            } catch {
                return (.couldNotCheck("an unreadable answer"), nil)
            }
        }
        return decide(found, seen: seen, now: now)
    }

    static func since(_ seen: Seen?, now: Date) -> Date {
        guard let seen else { return now - firstLook }
        return seen.after - slack
    }

    /// Unread Inbox mail received since `since`, newest first, and when each came.
    static func request(_ check: PushCheck, since: Date) -> URLRequest? {
        guard let url = URL(string: check.apiUrl), url.scheme == "https" else { return nil }
        let account = check.accountId
        let body: [String: Any] = [
            "using": ["urn:ietf:params:jmap:core", "urn:ietf:params:jmap:mail"],
            "methodCalls": [
                [
                    "Email/query",
                    [
                        "accountId": account,
                        "filter": [
                            "inMailbox": check.inboxId, "notKeyword": "$seen",
                            "after": since.formatted(.iso8601),
                        ],
                        "sort": [["property": "receivedAt", "isAscending": false]],
                        "limit": 10,
                    ] as [String: Any],
                    "q",
                ],
                [
                    "Email/get",
                    [
                        "accountId": account,
                        "#ids": ["resultOf": "q", "name": "Email/query", "path": "/ids"],
                        "properties": ["id", "receivedAt"],
                    ] as [String: Any],
                    "g",
                ],
            ],
        ]
        var request = URLRequest(url: url, timeoutInterval: 10)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue(check.authorization, forHTTPHeaderField: "Authorization")
        request.httpBody = try? JSONSerialization.data(withJSONObject: body)
        return request
    }

    /// The messages the answer lists; a method error is the server's reason.
    static func found(in data: Data) throws -> [Found] {
        guard let answer = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
            let responses = answer["methodResponses"] as? [[Any]]
        else { throw Failure(reason: "an unreadable answer") }
        for response in responses where (response.first as? String) == "error" {
            let type = ((response.dropFirst().first as? [String: Any])?["type"] as? String) ?? "unknown"
            throw Failure(reason: "the server refused it (\(type))")
        }
        guard let get = responses.first(where: { ($0.first as? String) == "Email/get" }),
            let list = (get.dropFirst().first as? [String: Any])?["list"] as? [[String: Any]]
        else { throw Failure(reason: "an unreadable answer") }
        return list.compactMap { email in
            guard let id = email["id"] as? String, let received = email["receivedAt"] as? String,
                let at = try? Date(received, strategy: .iso8601)
            else { return nil }
            return Found(id: id, receivedAt: at)
        }
    }

    /// New is what hasn't been announced; what to remember afterwards.
    static func decide(_ found: [Found], seen: Seen?, now: Date) -> (Outcome, Seen) {
        let announced = seen?.announced ?? []
        let new = found.filter { !announced.contains($0.id) }
        let latest = ([seen?.after ?? (now - firstLook)] + found.map(\.receivedAt)).max() ?? now
        let remember = Array((announced + new.map(\.id)).suffix(remembered))
        let outcome: Outcome = new.isEmpty ? .nothingNew : .newInboxMail(new.count)
        return (outcome, Seen(after: latest, announced: remember))
    }

    /// Several accounts in one notice: loud if any has new Inbox mail.
    static func combined(_ outcomes: [Outcome]) -> Outcome {
        let new = outcomes.reduce(0) { total, outcome in
            if case .newInboxMail(let count) = outcome { return total + count }
            return total
        }
        if new > 0 { return .newInboxMail(new) }
        if let failed = outcomes.first(where: { if case .couldNotCheck = $0 { true } else { false } }) {
            return failed
        }
        return .nothingNew
    }
}
