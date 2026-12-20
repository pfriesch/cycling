import AccessoryNotifications
import AccessoryTransportExtension
import ExtensionFoundation
import Foundation

/// Receives the notifications the person chose to forward to VANA's
/// accessory. The string below is a deliberately small custom wire format:
/// source, title, subtitle and body separated by unit separators, with
/// notification updates and removals encoded as their own records. The C606
/// side will grow a real binary protocol once the transport is in place.
@main
struct ExactAccessoryData: AccessoryDataProvider {
    var extensionPoint: AppExtensionPoint {
        Identifier("com.apple.accessory-data-provider")
        Implementing {
            NotificationsForwarding {
                NotificationHandler()
            }
        }
    }
}

final class NotificationHandler: NotificationsForwarding.AccessoryNotificationsHandler {
    private var session: NotificationsForwarding.Session?

    func didActivate(for session: NotificationsForwarding.Session) {
        self.session = session
    }

    func didInvalidate() {
        session = nil
    }

    func addNotification(_ notification: AccessoryNotification, alertingContext: AlertingContext) async throws -> Bool {
        guard alertingContext.shouldAlert, let session else { return false }
        let data = encode(notification)
        let message = AccessoryMessage {
            AccessoryMessage.Payload(transport: .bluetooth, data: data)
        }
        try await session.send(message: message)
        return true
    }

    func updateNotification(_ notification: AccessoryNotification) {
        guard let session else { return }
        let data = encode(notification)
        let message = AccessoryMessage {
            AccessoryMessage.Payload(transport: .bluetooth, data: data)
        }
        Task { try? await session.send(message: message) }
    }

    func removeNotification(identifier: AccessoryNotification.Identifier) {
        guard let session else { return }
        let data = Data("remove\u{1f}\(identifier.sourceIdentifier)\u{1f}\(identifier.notificationIdentifier)".utf8)
        let message = AccessoryMessage {
            AccessoryMessage.Payload(transport: .bluetooth, data: data)
        }
        Task { try? await session.send(message: message) }
    }

    func removeAllNotifications() {
        guard let session else { return }
        let message = AccessoryMessage {
            AccessoryMessage.Payload(transport: .bluetooth, data: Data("clear\u{1f}".utf8))
        }
        Task { try? await session.send(message: message) }
    }

    func messageHandler(_ message: TransportMessage) {}

    private func encode(_ notification: AccessoryNotification) -> Data {
        let fields = [
            "notify",
            notification.identifier.sourceIdentifier,
            notification.identifier.notificationIdentifier,
            notification.sourceName,
            notification.title ?? "",
            notification.subtitle ?? "",
            notification.body?.string ?? "",
        ]
        return Data(fields.joined(separator: "\u{1f}").utf8)
    }
}
