import XCTest

@testable import NeverlightMail

/// Async bridge calls (#283): every one runs through the FFI crate's
/// `guarded`, so a panic in Rust fails the call instead of leaving its
/// Swift caller waiting for a callback that never comes.
final class FfiAsyncTests: XCTestCase {
    /// A panic in an async call ends the Swift side's await with an error,
    /// instead of leaving it waiting for a callback that never comes.
    func testAPanicInAnAsyncCallFailsTheCall() async {
        let outcome = Outcome()
        Task.detached {
            do {
                _ = try await ffi_fixture_async_panic()
                await outcome.set("returned")
            } catch {
                await outcome.set("failed: \(error)")
            }
        }
        for _ in 0..<250 where await outcome.value == nil {
            try? await Task.sleep(for: .milliseconds(20))
        }
        let value = await outcome.value
        XCTAssertNotNil(value, "the call never ended")
        XCTAssertTrue(value?.hasPrefix("failed") ?? false, value ?? "")
    }

    private actor Outcome {
        var value: String?
        func set(_ value: String) { self.value = value }
    }
}
