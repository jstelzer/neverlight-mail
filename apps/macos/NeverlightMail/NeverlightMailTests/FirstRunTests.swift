import UserNotifications
import XCTest

@testable import NeverlightMail

/// The first-run flow and the banner choice (#323).
final class FirstRunTests: XCTestCase {
    private func defaults() throws -> UserDefaults {
        let name = "FirstRunTests.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: name))
        addTeardownBlock { defaults.removePersistentDomain(forName: name) }
        return defaults
    }

    func testTheStepsWithAndWithoutUpdates() {
        XCTAssertEqual(FirstRunFlow(offersUpdates: true).steps, [.notifications, .updates, .done], "macOS")
        XCTAssertEqual(FirstRunFlow(offersUpdates: false).steps, [.notifications, .done], "iOS, or a Debug Mac build")
    }

    func testNextAndBackStayInTheFlow() {
        var flow = FirstRunFlow(offersUpdates: true)
        XCTAssertFalse(flow.canGoBack, "nothing before the first step")
        flow.back()
        XCTAssertEqual(flow.step, .notifications)
        flow.next()
        XCTAssertEqual(flow.step, .updates)
        XCTAssertTrue(flow.canGoBack)
        flow.next()
        XCTAssertTrue(flow.isFinished)
        XCTAssertFalse(flow.canGoBack, "done is done: its choices are already made")
        flow.next()
        XCTAssertEqual(flow.step, .done)
    }

    func testANewInstallStartsWithEverythingOff() throws {
        let banners = BannerPreferences(defaults: try defaults())
        XCTAssertNil(banners.choice)
        XCTAssertEqual(BannerChoice.initial(authorization: .notDetermined), .off)
        XCTAssertEqual(NotificationLevel(banners: .off, push: .off), .none, "the step starts at None")
    }

    /// Before #323 the system was asked at launch, and allowing it turned
    /// banners on: an update keeps them.
    func testAnInstallThatAllowedNotificationsKeepsItsBanners() {
        XCTAssertEqual(BannerChoice.initial(authorization: .authorized), .on)
        XCTAssertEqual(BannerChoice.initial(authorization: .provisional), .on)
        XCTAssertEqual(BannerChoice.initial(authorization: .denied), .off)
    }

    func testAMadeChoiceIsKept() async throws {
        let banners = BannerPreferences(defaults: try defaults())
        banners.choice = .off
        let settled = await MailState.settledBannerChoice(banners)
        XCTAssertEqual(settled, .off, "a choice made isn't settled again from the system's permission")
        banners.choice = .on
        let settledOn = await MailState.settledBannerChoice(banners)
        XCTAssertEqual(settledOn, .on)
    }

    func testLaunchAsksTheSystemOnlyForBannersChosen() {
        XCTAssertFalse(MailState.asksPermissionAtLaunch(.off))
        XCTAssertTrue(MailState.asksPermissionAtLaunch(.on))
    }

    func testTheLevelsMapOntoBannersAndPush() {
        for level in NotificationLevel.allCases {
            XCTAssertEqual(NotificationLevel(banners: level.banners, push: level.push), level)
        }
        XCTAssertEqual(NotificationLevel.none.banners, .off)
        XCTAssertEqual(NotificationLevel.none.push, .off)
        XCTAssertEqual(NotificationLevel.whileRunning.push, .off)
        XCTAssertEqual(NotificationLevel.alsoClosed.banners, .on)
        XCTAssertEqual(NotificationLevel.alsoClosed.push, .on)
        // Settings keeps them apart: push on with banners off is still push.
        XCTAssertEqual(NotificationLevel(banners: .off, push: .on), .alsoClosed)
    }

    /// A connect where no account was reached doesn't show the flow: its
    /// choices act on connected accounts.
    func testTheFlowWaitsForAConnectedAccount() {
        XCTAssertFalse(FirstRunFlow.shouldShow(isDue: true, isShowing: false, connectedAccounts: 0))
        XCTAssertTrue(FirstRunFlow.shouldShow(isDue: true, isShowing: false, connectedAccounts: 1))
        XCTAssertFalse(
            FirstRunFlow.shouldShow(isDue: true, isShowing: true, connectedAccounts: 1), "a reconnect while it's up")
        XCTAssertFalse(FirstRunFlow.shouldShow(isDue: false, isShowing: false, connectedAccounts: 1), "seen")
    }

    func testTheFlowIsShownOnce() throws {
        let prefs = FirstRunPreferences(defaults: try defaults())
        XCTAssertTrue(prefs.isDue)
        prefs.markSeen()
        XCTAssertFalse(prefs.isDue)
    }
}

/// Notification choices made while an earlier one waits on the system's
/// prompt (#324 review): the last one made is what's set.
@MainActor
final class NotificationChoiceLaneTests: XCTestCase {
    /// Banners and push as a fake MailState keeps them. Turning banners on
    /// waits, like the system's prompt, until the test lets it go on.
    private final class Fake {
        var banners = BannerChoice.off
        var push = PushChoice.off
        var prompt: CheckedContinuation<Void, Never>?

        var effects: NotificationChoiceLane.Effects {
            NotificationChoiceLane.Effects(
                banners: { self.banners },
                push: { self.push },
                setBanners: { choice in
                    self.banners = choice
                    guard choice == .on else { return }
                    await withCheckedContinuation { self.prompt = $0 }
                },
                setPush: { self.push = $0 }
            )
        }
    }

    private func waitForPrompt(_ fake: Fake) async {
        while fake.prompt == nil { await Task.yield() }
    }

    func testAChoiceMadeDuringThePromptIsTheOneSet() async {
        let lane = NotificationChoiceLane()
        let fake = Fake()
        // Also when it's closed: the system's prompt is up...
        let first = Task { await lane.apply(.alsoClosed, fake.effects) }
        await waitForPrompt(fake)
        // ...and None is chosen before it's answered.
        let second = Task { await lane.apply(.none, fake.effects) }
        for _ in 0..<50 { await Task.yield() }
        fake.prompt?.resume()
        await first.value
        await second.value
        XCTAssertEqual(fake.banners, .off, "None was chosen last")
        XCTAssertEqual(fake.push, .off, "None was chosen last: push mustn't be turned on after it")
    }
}
