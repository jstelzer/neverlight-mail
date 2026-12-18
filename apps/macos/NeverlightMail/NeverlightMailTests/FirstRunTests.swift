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

    func testTheFlowIsShownOnce() throws {
        let prefs = FirstRunPreferences(defaults: try defaults())
        XCTAssertTrue(prefs.isDue)
        prefs.markSeen()
        XCTAssertFalse(prefs.isDue)
    }
}
