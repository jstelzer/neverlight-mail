import Foundation

/// The action error alert: what failed, and retrying it.
extension MailState {
    func presentActionError(title: String, message: String, retry: MessageActionRetry?) {
        let next = ActionErrorStateMachine.present(
            current: currentActionErrorState(),
            title: title,
            message: message,
            retryable: retry != nil
        )
        actionErrorTitle = next.title
        actionErrorMessage = next.message
        actionRetry = retry
        showActionError = next.isVisible
    }

    func clearActionError() {
        let next = ActionErrorStateMachine.clear(current: currentActionErrorState())
        actionErrorTitle = next.title
        actionErrorMessage = next.message
        showActionError = next.isVisible
        actionRetry = nil
    }

    func retryLastAction() {
        guard let retry = actionRetry else { return }
        diagnosticsActionRetryCount += 1
        let retryFields: [String: String] = {
            switch retry {
            case .delete(let message):
                return ["type": "delete", "messageId": message.id]
            case .move(let message, let destination):
                return ["type": "move", "messageId": message.id, "destination": destination.name]
            }
        }()
        trace(beginOperation("action-retry"), "invoked", retryFields)
        let next = ActionErrorStateMachine.beginRetry(current: currentActionErrorState())
        actionErrorTitle = next.title
        actionErrorMessage = next.message
        showActionError = next.isVisible
        actionRetry = nil
        switch retry {
        case .delete(let message):
            requestDeleteMessage(message)
        case .move(let message, let destination):
            requestMoveMessage(message, to: destination)
        }
    }

    func currentActionErrorState() -> ActionErrorState {
        ActionErrorState(
            title: actionErrorTitle,
            message: actionErrorMessage,
            isVisible: showActionError,
            isRetryable: actionRetry != nil
        )
    }
}
