import XCTest

@testable import NeverlightMail

/// The Rust↔Swift boundary (#33): every bridge type crosses with its fields
/// intact, in both directions, using the FFI crate's fixtures
/// (neverlight-mail-ffi/src/bridge/fixtures.rs). `just mac xcode-test-asan-debug`
/// runs these under Address Sanitizer, which watches the ownership handoffs.
final class FfiBoundaryTests: XCTestCase {
    /// The fixtures' non-ASCII sample: strings cross as UTF-8 bytes.
    private let unicode = "Grüße 📬 — ünïcode"

    /// The From list (#152): core's order, the last sent from first, and
    /// past the end is nil.
    func testSendersCrossInOrder() {
        let senders = ffi_fixture_senders()
        XCTAssertEqual(senders.sender_count(), 2)
        XCTAssertEqual(senders.sender_at(0)?.toString(), "grüße@example.com")
        XCTAssertEqual(senders.sender_at(1)?.toString(), "me@example.com")
        XCTAssertNil(senders.sender_at(2))
    }

    func testFolderListCrossesEveryField() throws {
        let list = ffi_fixture_folders()
        XCTAssertEqual(list.folder_count(), 2)
        let inbox = try XCTUnwrap(list.folder_at(0))
        XCTAssertEqual(inbox.name.toString(), "Inbox")
        XCTAssertEqual(inbox.path.toString(), "Inbox")
        XCTAssertEqual(inbox.unread_count, 3)
        XCTAssertEqual(inbox.total_count, 42)
        XCTAssertEqual(inbox.mailbox_id.toString(), "inbox")
        XCTAssertEqual(inbox.role?.toString(), "inbox")
        XCTAssertEqual(inbox.sort_order, 7)
        XCTAssertNil(inbox.parent_id)
        let child = try XCTUnwrap(list.folder_at(1))
        XCTAssertEqual(child.name.toString(), unicode)
        XCTAssertNil(child.role)
        XCTAssertEqual(child.parent_id?.toString(), "inbox")
        // Rights cross as core's bits and come back as core's answers (#103).
        XCTAssertEqual(inbox.rights, ffi_all_rights())
        XCTAssertNil(ffi_flag_refusal(inbox.rights, "Inbox", "seen"))
        XCTAssertEqual(
            ffi_flag_refusal(child.rights, unicode, "flagged")?.toString(),
            "You can't star or unstar messages in \(unicode)"
        )
        XCTAssertEqual(
            ffi_move_refusal(inbox.rights, "Inbox", child.rights, unicode)?.toString(),
            "You can't move messages into \(unicode)"
        )
        XCTAssertEqual(
            ffi_move_refusal(child.rights, unicode, inbox.rights, "Inbox")?.toString(),
            "You can't move or delete messages from \(unicode)"
        )
        XCTAssertNil(list.folder_at(2))
    }

    func testMessageListCrossesEveryField() throws {
        let list = ffi_fixture_messages()
        XCTAssertEqual(list.message_count(), 2)
        let m = try XCTUnwrap(list.message_at(0))
        XCTAssertEqual(m.email_id.toString(), "e1")
        XCTAssertEqual(m.account_id.toString(), "acct")
        XCTAssertEqual(m.subject.toString(), "Hello")
        XCTAssertEqual(m.from.toString(), "Alice <alice@example.test>")
        XCTAssertEqual(m.to.toString(), "bob@example.test")
        XCTAssertEqual(m.cc.toString(), "")
        XCTAssertEqual(m.date.toString(), "2026-12-10")
        XCTAssertFalse(m.is_read)
        XCTAssertTrue(m.is_starred)
        XCTAssertTrue(m.has_attachments)
        XCTAssertEqual(m.thread_id?.toString(), "t1")
        XCTAssertEqual(m.mailbox_id.toString(), "inbox")
        XCTAssertEqual(m.timestamp, 1_796_939_089)
        XCTAssertEqual(m.message_id.toString(), "m1@example.test")
        XCTAssertNil(m.in_reply_to)
        XCTAssertEqual(m.reply_to?.toString(), "replies@example.test")
        XCTAssertEqual(list.message_at(1)?.subject.toString(), unicode)
        XCTAssertNil(list.message_at(2))
    }

    func testThreadListCrossesEveryField() throws {
        let list = ffi_fixture_threads()
        XCTAssertEqual(list.thread_count(), 1)
        XCTAssertTrue(list.has_more())
        let t = try XCTUnwrap(list.thread_at(0))
        XCTAssertEqual(t.thread_id.toString(), "t1")
        XCTAssertEqual(t.account_id.toString(), "acct")
        XCTAssertEqual(t.mailbox_id.toString(), "inbox")
        XCTAssertEqual(t.message_count, 5)
        XCTAssertEqual(t.unread_count, 2)
        XCTAssertTrue(t.is_starred)
        XCTAssertFalse(t.has_attachments)
        XCTAssertEqual(t.participants.toString(), "Alice, Bob")
        XCTAssertEqual(list.latest_at(0)?.email_id.toString(), "e1")
        XCTAssertNil(list.thread_at(1))
        XCTAssertNil(list.latest_at(1))
    }

    func testAccountListCrossesEveryField() throws {
        let list = ffi_fixture_accounts()
        XCTAssertEqual(list.account_count(), 1)
        let a = try XCTUnwrap(list.account_at(0))
        XCTAssertEqual(a.id.toString(), "acct")
        XCTAssertEqual(a.label.toString(), unicode)
        XCTAssertEqual(a.jmap_url.toString(), "https://jmap.example.test/.well-known/jmap")
        XCTAssertEqual(a.username.toString(), "alice")
        XCTAssertEqual(a.email.toString(), "alice@example.test")
        XCTAssertNil(list.account_at(1))
    }

    func testBodyCrossesTextAndEveryByte() throws {
        let body = ffi_fixture_body()
        XCTAssertEqual(body.body_markdown().toString(), "# \(unicode)\n\nBody")
        XCTAssertEqual(body.body_plain().toString(), "\(unicode)\n\nBody")
        XCTAssertEqual(body.attachment_count(), 1)
        let info = try XCTUnwrap(body.attachment_info_at(0))
        XCTAssertEqual(info.filename.toString(), "notes.txt")
        XCTAssertEqual(info.mime_type.toString(), "text/plain")
        XCTAssertEqual(info.data_size, 256)
        XCTAssertFalse(info.is_image)
        XCTAssertEqual(Array(body.attachment_bytes_at(0)), (0...255).map { UInt8($0) })
        XCTAssertNil(body.attachment_info_at(1))
    }

    func testResumedDraftCrossesFieldsAndAttachment() throws {
        let resumed = ffi_fixture_resumed_draft()
        let d = resumed.draft()
        XCTAssertEqual(d.draft_id.toString(), "d1")
        XCTAssertEqual(d.from.toString(), "alice@example.test")
        XCTAssertEqual(d.to.toString(), "Bob <bob@example.test>, jo")
        XCTAssertEqual(d.cc.toString(), "")
        XCTAssertEqual(d.bcc.toString(), "Carol <carol@example.test>")
        XCTAssertEqual(d.subject.toString(), unicode)
        XCTAssertEqual(d.body.toString(), "First line\nSecond line")
        XCTAssertEqual(d.in_reply_to?.toString(), "parent@example.test")
        XCTAssertNil(d.references)
        XCTAssertEqual(RespondsTo(d.responds_to), .reply(emailId: "M1"))
        XCTAssertEqual(resumed.attachment_count(), 1)
        XCTAssertEqual(resumed.attachment_info_at(0)?.data_size, 256)
        XCTAssertEqual(resumed.attachment_bytes_at(0).len(), 256)
    }

    func testEveryErrorCaseArrivesWithItsFields() {
        XCTAssertEqual(ffi_fixture_error_count(), 9)
        for index in 0..<ffi_fixture_error_count() {
            XCTAssertThrowsError(try ffi_fixture_error(index), "case \(index)") { error in
                guard let ffi = error as? FfiError else {
                    return XCTFail("case \(index): not an FfiError: \(error)")
                }
                assertErrorCase(ffi, index: index)
            }
        }
        XCTAssertNoThrow(try ffi_fixture_error(ffi_fixture_error_count()))
    }

    private func assertErrorCase(_ error: FfiError, index: UInt32) {
        let message = "case \(index): \(unicode)"
        switch (index, error) {
        case (0, .NeedsSetup):
            break
        case (1, .TokenNeeded(let accountId, let username, let jmapUrl)):
            XCTAssertEqual(accountId.toString(), "acct")
            XCTAssertEqual(username.toString(), "alice")
            XCTAssertEqual(jmapUrl.toString(), "https://jmap.example.test")
        case (2, .OAuthReauth(let accountId)):
            XCTAssertEqual(accountId.toString(), "acct")
        case (3, .Reconnect(let text)), (4, .RetryLater(let text)), (5, .Resync(let text)),
            (6, .Failed(let text)), (7, .NeedsCredentials(let text)):
            XCTAssertEqual(text.toString(), message)
        case (8, .ConfirmMailbox(let accountId, let confirmationId, let question)):
            XCTAssertEqual(confirmationId.toString(), "confirm-1")
            XCTAssertEqual(accountId.toString(), "acct")
            XCTAssertEqual(question.toString(), message)
        default:
            XCTFail("case \(index) arrived as \(error)")
        }
    }

    func testStringsRoundTrip() {
        for value in ["", "plain", unicode, String(repeating: "x", count: 100_000)] {
            XCTAssertEqual(ffi_fixture_echo_string(value).toString(), value)
        }
    }

    func testBytesRoundTrip() {
        for bytes in [[], [0], (0...255).map { UInt8($0) }] as [[UInt8]] {
            let vec = RustVec<UInt8>()
            for byte in bytes { vec.push(value: byte) }
            XCTAssertEqual(Array(ffi_fixture_echo_bytes(vec)), bytes)
        }
    }

    func testDraftRoundTripsWithAndWithoutOptionals() {
        let originals: [RespondsTo?] = [nil, .reply(emailId: unicode), .forward(emailId: "M2")]
        for (optional, original) in zip([nil, "x@example.test", "y@example.test"] as [String?], originals) {
            let sent = FfiDraft(
                draft_id: "d1".intoRustString(), from: "a@example.test".intoRustString(),
                to: "b@example.test, jo".intoRustString(), cc: "".intoRustString(),
                bcc: "Carol <c@example.test>".intoRustString(), subject: unicode.intoRustString(),
                body: "one\ntwo".intoRustString(),
                in_reply_to: optional?.intoRustString(), references: optional?.intoRustString(),
                responds_to: RespondsTo.ffi(original))
            let back = ffi_fixture_echo_draft(sent)
            XCTAssertEqual(back.draft_id.toString(), "d1")
            XCTAssertEqual(back.from.toString(), "a@example.test")
            XCTAssertEqual(back.to.toString(), "b@example.test, jo")
            XCTAssertEqual(back.cc.toString(), "")
            XCTAssertEqual(back.bcc.toString(), "Carol <c@example.test>")
            XCTAssertEqual(back.subject.toString(), unicode)
            XCTAssertEqual(back.body.toString(), "one\ntwo")
            XCTAssertEqual(back.in_reply_to?.toString(), optional)
            XCTAssertEqual(back.references?.toString(), optional)
            XCTAssertEqual(RespondsTo(back.responds_to), original)
        }
    }

    func testSettingsRoundTripWithEnumsAndOptionalNumber() {
        for (auth, mode, cap) in [(FfiAuthKind.Token, FfiHistorySyncMode.Off, nil), (.OAuth, .On, 500)]
            as [(FfiAuthKind, FfiHistorySyncMode, UInt32?)]
        {
            let back = ffi_fixture_echo_settings(
                FfiAccountSettings(
                    id: "acct".intoRustString(), label: unicode.intoRustString(),
                    jmap_url: "https://jmap.example.test".intoRustString(),
                    username: "alice".intoRustString(),
                    email_addresses: "a@example.test, b@example.test".intoRustString(),
                    auth: auth, history_sync: mode, max_per_mailbox: cap))
            XCTAssertEqual(back.id.toString(), "acct")
            XCTAssertEqual(back.label.toString(), unicode)
            XCTAssertEqual(back.jmap_url.toString(), "https://jmap.example.test")
            XCTAssertEqual(back.username.toString(), "alice")
            XCTAssertEqual(back.email_addresses.toString(), "a@example.test, b@example.test")
            XCTAssertEqual("\(back.auth)", "\(auth)")
            XCTAssertEqual("\(back.history_sync)", "\(mode)")
            XCTAssertEqual(back.max_per_mailbox, cap)
        }
    }

    func testOAuthCallbackRoundTrips() {
        for issuerParameter in [FfiIssuerParameter.Sent, .NotAdvertised] {
            let back = ffi_fixture_echo_callback(
                FfiOAuthCallback(
                    callback_url: "app://cb?code=c&state=s".intoRustString(),
                    redirect_uri: "app://cb".intoRustString(), state: "s".intoRustString(),
                    issuer: "https://auth.example.test".intoRustString(),
                    issuer_parameter: issuerParameter,
                    token_endpoint: "https://auth.example.test/token".intoRustString(),
                    client_id: "client".intoRustString(), resource: "https://jmap.example.test".intoRustString(),
                    pkce_verifier: unicode.intoRustString(),
                    optional_scope: "urn:ietf:params:jmap:core https://www.fastmail.com/dev/maskedemail"
                        .intoRustString()))
            XCTAssertEqual(back.callback_url.toString(), "app://cb?code=c&state=s")
            XCTAssertEqual(back.redirect_uri.toString(), "app://cb")
            XCTAssertEqual(back.state.toString(), "s")
            XCTAssertEqual(back.issuer.toString(), "https://auth.example.test")
            XCTAssertEqual("\(back.issuer_parameter)", "\(issuerParameter)")
            XCTAssertEqual(back.token_endpoint.toString(), "https://auth.example.test/token")
            XCTAssertEqual(back.client_id.toString(), "client")
            XCTAssertEqual(back.resource.toString(), "https://jmap.example.test")
            XCTAssertEqual(back.pkce_verifier.toString(), unicode)
            XCTAssertEqual(
                back.optional_scope.toString(), "urn:ietf:params:jmap:core https://www.fastmail.com/dev/maskedemail")
        }
    }

    func testOAuthGrantRoundTrips() {
        let back = ffi_fixture_echo_oauth_grant(
            FfiOAuthGrant(
                issuer: "https://auth.example.test".intoRustString(),
                client_id: unicode.intoRustString(),
                resource: "https://jmap.example.test".intoRustString(),
                token_endpoint: "https://auth.example.test/token".intoRustString(),
                scope: "urn:ietf:params:oauth:scope:mail \(unicode)".intoRustString()))
        XCTAssertEqual(back.issuer.toString(), "https://auth.example.test")
        XCTAssertEqual(back.client_id.toString(), unicode)
        XCTAssertEqual(back.resource.toString(), "https://jmap.example.test")
        XCTAssertEqual(back.token_endpoint.toString(), "https://auth.example.test/token")
        XCTAssertEqual(back.scope.toString(), "urn:ietf:params:oauth:scope:mail \(unicode)")
    }

    func testEnumsRoundTrip() {
        guard case .Everywhere = ffi_fixture_echo_discarded(.Everywhere) else {
            return XCTFail("Everywhere didn't come back")
        }
        guard
            case .ServerCopyLeft(let message) = ffi_fixture_echo_discarded(
                .ServerCopyLeft(message: unicode.intoRustString()))
        else {
            return XCTFail("ServerCopyLeft didn't come back")
        }
        XCTAssertEqual(message.toString(), unicode)
        XCTAssertEqual("\(ffi_fixture_echo_scope(.Sender))", "Sender")
        XCTAssertEqual("\(ffi_fixture_echo_scope(.All))", "All")
    }

    func testOutgoingAttachmentsTakeOwnedBytes() {
        let attachments = ffi_new_attachments()
        for name in ["a.txt", unicode] {
            let bytes = RustVec<UInt8>()
            for byte in 0...255 { bytes.push(value: UInt8(byte)) }
            attachments.add(name.intoRustString(), "text/plain".intoRustString(), bytes)
        }
        XCTAssertEqual(attachments.count(), 2)
    }

    /// Core's attachment rule (#99) answers across the boundary: nil when a
    /// file fits, the reason as text when it doesn't, names intact.
    func testAttachmentRefusalCrosses() {
        XCTAssertNil(ffi_attachment_refusal_local(0, "notes.txt", 1024))
        let limit = 25 * 1024 * 1024
        XCTAssertEqual(
            ffi_attachment_refusal_local(UInt64(limit), unicode, 1)?.toString(),
            "attachments would total 25.1 MB; a draft keeps up to 25 MB"
        )
    }

    /// The outbox (#11): one message in each state, every field.
    func testOutboxListCrossesEveryStateAndField() throws {
        let list = ffi_fixture_outbox()
        XCTAssertEqual(list.outbox_count(), 3)
        let queued = try XCTUnwrap(list.outbox_at(0))
        XCTAssertEqual(queued.draft_id.toString(), "q1")
        XCTAssertEqual(queued.to.toString(), "Bob <bob@example.test>")
        XCTAssertEqual(queued.subject.toString(), unicode)
        XCTAssertEqual(queued.queued_at, 1_796_939_000_000)
        guard case .Queued = queued.state else { return XCTFail("q1 isn't Queued") }
        XCTAssertEqual(queued.attempts, 2)
        XCTAssertEqual(queued.next_attempt_at, 1_796_939_060_000)
        XCTAssertEqual(queued.error?.toString(), "offline")

        let sending = try XCTUnwrap(list.outbox_at(1))
        guard case .Sending = sending.state else { return XCTFail("s1 isn't Sending") }
        XCTAssertNil(sending.next_attempt_at)
        XCTAssertNil(sending.error)

        let failed = try XCTUnwrap(list.outbox_at(2))
        guard case .Failed = failed.state else { return XCTFail("f1 isn't Failed") }
        XCTAssertEqual(failed.attempts, 1)
        XCTAssertEqual(failed.error?.toString(), "No sending identity")
        XCTAssertNil(list.outbox_at(3))
    }

    /// The auto-reply (#178): the form crosses both ways, its summary, a bad day.
    func testAutoReplyCrossesBothWays() throws {
        let read = ffi_fixture_vacation()
        let form = try XCTUnwrap(read.vacation_form())
        guard case .On = form.reply else { return XCTFail("not On") }
        XCTAssertEqual(form.from.toString(), "")
        XCTAssertEqual(form.back.toString(), "")
        XCTAssertEqual(form.subject.toString(), unicode)
        XCTAssertEqual(form.text.toString(), "\(unicode)\nBack soon.")
        XCTAssertEqual(read.vacation_summary()?.toString(), "replying")

        let status = MailStore.autoReplyStatus(read)
        guard case .known(var edited, summary: "replying") = status else { return XCTFail("\(status)") }
        let day = try XCTUnwrap(MailStore.day("2030-01-10"))
        XCTAssertEqual(MailStore.dayText(day), "2030-01-10")
        edited.dayBack = day
        edited.reply = .off
        let saved = try read.vacation_edited(MailStore.ffiForm(edited))
        guard case .known(let back, summary: nil) = MailStore.autoReplyStatus(saved) else {
            return XCTFail("still on")
        }
        XCTAssertEqual(back, edited)

        var bad = MailStore.ffiForm(edited)
        bad.back = RustString("Friday")
        XCTAssertThrowsError(try read.vacation_edited(bad)) { error in
            guard case .Failed(let message) = error as? FfiError else { return XCTFail("\(error)") }
            XCTAssertTrue(message.toString().contains("Friday"))
        }
    }

    func testOutboxResultsRoundTrip() {
        let drained = ffi_fixture_echo_drained(FfiDrained(sent: 2, failed: 1, next_attempt_at: 42))
        XCTAssertEqual(drained.sent, 2)
        XCTAssertEqual(drained.failed, 1)
        XCTAssertEqual(drained.next_attempt_at, 42)
        let idle = ffi_fixture_echo_drained(FfiDrained(sent: 0, failed: 0, next_attempt_at: nil))
        XCTAssertNil(idle.next_attempt_at)
        XCTAssertEqual("\(ffi_fixture_echo_unqueued(.Done))", "Done")
        XCTAssertEqual("\(ffi_fixture_echo_unqueued(.Sending))", "Sending")
        XCTAssertEqual("\(ffi_fixture_echo_unqueued(.NotQueued))", "NotQueued")
    }

    /// Many handoffs of each kind, so a leak or a double free shows under ASan.
    func testRepeatedHandoffs() {
        for _ in 0..<500 {
            _ = ffi_fixture_folders().folder_at(1)?.name.toString()
            _ = ffi_fixture_threads().latest_at(0)?.subject.toString()
            _ = Array(ffi_fixture_body().attachment_bytes_at(0))
            _ = ffi_fixture_echo_string(unicode).toString()
            _ = try? ffi_fixture_error(6)
            _ = ffi_fixture_outbox().outbox_at(0)?.subject.toString()
            _ = ffi_fixture_vacation().vacation_form()?.text.toString()
        }
    }
}
