import AccessoryTransportExtension
import ExtensionFoundation
import Foundation

/// Relays the system's encrypted notification payloads to the C606. The BLE
/// accessory transport is not on the firmware yet, so it reports the channel
/// unavailable rather than pretending a notification reached the bike
/// computer.
@main
struct ExactAccessoryTransport: AccessoryTransportAppExtension {
    func accept(sessionRequest: AccessoryTransportSession.Request) -> AccessoryTransportSession.Request.Decision {
        sessionRequest.accept { TransportHandler(session: sessionRequest.session) }
    }
}

final class TransportHandler: AccessoryTransportSession.EventHandler {
    private let session: AccessoryTransportSession

    init(session: AccessoryTransportSession) {
        self.session = session
    }

    func messageReceived(_ message: TransportMessage, completion: @escaping @Sendable (AccessoryMessage.Result) -> Void) {
        completion(.failure(.transportUnavailable))
    }

    func sessionInvalidated(error: AccessoryTransportSession.Error?) {}
}
