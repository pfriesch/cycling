import AccessoryTransportExtension
import ExtensionFoundation
import Foundation

/// Key exchange for Accessory Notifications. The framework owns the HPKE
/// exchange and gives this extension the wrapped key to forward to the
/// accessory; the accessory's key pair and decryption live on the C606 side
/// and are added with the firmware transport.
@main
struct ExactAccessorySecurity: AccessoryTransportSecurity {
    @AppExtensionPoint.Bind
    static var boundExtensionPoint: AppExtensionPoint {
        Identifier("com.apple.accessory-transport-security")
    }

    func accept(sessionRequest: AccessorySecuritySession.Request) -> AccessorySecuritySession.Request.Decision {
        sessionRequest.accept { SecurityHandler(session: sessionRequest.session) }
    }
}

final class SecurityHandler: AccessorySecuritySession.EventHandler {
    private let session: AccessorySecuritySession

    init(session: AccessorySecuritySession) {
        self.session = session
    }

    func messageReceived(_ message: SecurityMessage, completion: @escaping @Sendable (AccessoryMessage.Result) -> Void) {
        // The firmware has no key exchange transport yet. A future pass
        // forwards the encapsulated key to the C606 and only then completes.
        completion(.failure(.transportUnavailable))
    }

    func sessionInvalidated(error: AccessorySecuritySession.Error?) {}
}
