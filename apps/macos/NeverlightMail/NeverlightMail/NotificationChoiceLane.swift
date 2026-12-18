import Foundation

/// Notification choices, applied one at a time in the order they're made
/// (#323): the first run's notifications step and Settings' banner switch.
/// Turning banners or push on waits on the system's prompt, so without a lane
/// a choice made during that wait could finish first and be undone by the one
/// before it.
@MainActor
final class NotificationChoiceLane {
    /// What a choice reads and changes: MailState's in the app, a fake in tests.
    struct Effects {
        let banners: @MainActor () -> BannerChoice
        let push: @MainActor () -> PushChoice
        let setBanners: @MainActor (BannerChoice) async -> Void
        let setPush: @MainActor (PushChoice) async -> Void
    }

    /// Banners, then push, each changed only if it differs from what's set
    /// when this choice's turn comes.
    func apply(_ level: NotificationLevel, _ effects: Effects) async {
        await run {
            if level.banners != effects.banners() { await effects.setBanners(level.banners) }
            if level.push != effects.push() { await effects.setPush(level.push) }
        }
    }

    func apply(_ banners: BannerChoice, _ effects: Effects) async {
        await run {
            if banners != effects.banners() { await effects.setBanners(banners) }
        }
    }

    /// The last choice asked for; the next one starts when it ends.
    private var last: Task<Void, Never>?

    private func run(_ work: @escaping @MainActor () async -> Void) async {
        let previous = last
        let task = Task { @MainActor in
            await previous?.value
            await work()
        }
        last = task
        await task.value
    }
}
