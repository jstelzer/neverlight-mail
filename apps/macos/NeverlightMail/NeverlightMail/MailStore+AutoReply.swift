import Foundation

/// An account's auto-reply as its sheet edits it (#178). Core's
/// `VacationForm` takes the days as local `YYYY-MM-DD` text; here they're
/// dates for the date pickers, `nil` for none.
struct AutoReplyForm: Sendable, Equatable {
    var reply: AutoReplySwitch
    /// The first day away; `nil`: from now.
    var firstDayAway: Date?
    /// The day back, when replies stop; `nil`: until turned off.
    var dayBack: Date?
    /// Blank leaves it to the server.
    var subject: String
    var text: String
}

enum AutoReplySwitch: Sendable, Equatable {
    case on
    case off
}

/// What the app knows of an account's auto-reply.
enum AutoReplyStatus: Sendable, Equatable {
    /// Its server (or its sign-in) doesn't offer one.
    case notOffered
    /// `summary`: what it does now, while it's on ("replying until 2027-01-03").
    case known(AutoReplyForm, summary: String?)

    var summary: String? {
        guard case .known(_, let summary) = self else { return nil }
        return summary
    }
}

extension MailStore {
    /// Read the account's auto-reply; what was read is what a save starts from.
    func autoReply(accountId: String) async throws -> AutoReplyStatus {
        guard let session = sessions[accountId] else { throw MailStoreError.noSession }
        let read = try await session.vacation()
        if !removedAccounts.contains(accountId) { vacations[accountId] = read }
        return Self.autoReplyStatus(read)
    }

    /// Save the form, starting from what was last read (a day left as it was
    /// keeps its time). Throws `Failed` naming a day that isn't one.
    func saveAutoReply(accountId: String, form: AutoReplyForm) async throws -> AutoReplyStatus {
        guard let session = sessions[accountId], let was = vacations[accountId] else {
            throw MailStoreError.noSession
        }
        let edited = try was.vacation_edited(Self.ffiForm(form))
        let saved = try await session.save_vacation(edited)
        vacations[accountId] = saved
        return Self.autoReplyStatus(saved)
    }

    static func autoReplyStatus(_ vacation: FfiVacation) -> AutoReplyStatus {
        guard let form = vacation.vacation_form() else { return .notOffered }
        return .known(
            AutoReplyForm(
                reply: form.reply == .On ? .on : .off,
                firstDayAway: day(form.from.toString()),
                dayBack: day(form.back.toString()),
                subject: form.subject.toString(),
                text: form.text.toString()
            ),
            summary: vacation.vacation_summary()?.toString()
        )
    }

    static func ffiForm(_ form: AutoReplyForm) -> FfiVacationForm {
        FfiVacationForm(
            reply: form.reply == .on ? .On : .Off,
            from: RustString(dayText(form.firstDayAway)),
            back: RustString(dayText(form.dayBack)),
            subject: RustString(form.subject),
            text: RustString(form.text)
        )
    }

    /// Local `YYYY-MM-DD`, as core reads it (the system time zone).
    private static func dayFormatter() -> DateFormatter {
        let formatter = DateFormatter()
        formatter.calendar = Calendar(identifier: .gregorian)
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = .current
        formatter.dateFormat = "yyyy-MM-dd"
        return formatter
    }

    static func day(_ text: String) -> Date? {
        text.isEmpty ? nil : dayFormatter().date(from: text)
    }

    static func dayText(_ date: Date?) -> String {
        date.map { dayFormatter().string(from: $0) } ?? ""
    }
}
