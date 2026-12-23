import AccessoryNotifications
import AccessoryTransportExtension
import CoreBluetooth
import ExtensionFoundation
import Foundation

/// Receives the notifications the person chose to forward to Tornante's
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
    private let sender = NotificationSender()

    func didActivate(for session: NotificationsForwarding.Session) {
        self.session = session
    }

    func didInvalidate() {
        session = nil
    }

    func addNotification(_ notification: AccessoryNotification, alertingContext: AlertingContext) async throws -> Bool {
        guard alertingContext.shouldAlert else { return false }
        let title = notification.title ?? notification.sourceName
        let body = notification.body?.string ?? ""
        let line = body.isEmpty ? title : "\(title): \(body)"
        return await forward(line)
    }

    func updateNotification(_ notification: AccessoryNotification) {
        let title = notification.title ?? notification.sourceName
        let body = notification.body?.string ?? ""
        let line = body.isEmpty ? title : "\(title): \(body)"
        Task { _ = await forward(line) }
    }

    func removeNotification(identifier: AccessoryNotification.Identifier) {
        // The C606 shows one line at a time; clearing is the useful update.
        Task { _ = await forward("CLEAR") }
    }

    func removeAllNotifications() {
        Task { _ = await forward("CLEAR") }
    }

    /// Prefer the system's HPKE/security transport when it is available, and
    /// fall back to the direct authenticated GATT characteristic otherwise.
    private func forward(_ line: String) async -> Bool {
        if let session {
            let message = AccessoryMessage {
                AccessoryMessage.Payload(
                    transport: .bluetooth,
                    data: Data(line.utf8.prefix(32))
                )
            }
            do {
                try await session.send(message: message)
                return true
            } catch {}
        }
        return await sender.send(line)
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


/// Writes a notification line to the Tornante sync service's authenticated
/// notification characteristic. The sync service is the CCCD that is already
/// bonded to the accessory; the data provider connects as its own BLE central
/// so notification relay works while the main app is suspended.
final class NotificationSender: NSObject, CBCentralManagerDelegate, CBPeripheralDelegate {
    private let service = CBUUID(string: "56414E41-0001-4C69-6E6B-C606C606C606")
    private let notification = CBUUID(string: "56414E41-0005-4C69-6E6B-C606C606C606")
    private var central: CBCentralManager?
    private var peripheral: CBPeripheral?
    private var characteristic: CBCharacteristic?
    private var queue: [(String, CheckedContinuation<Bool, Never>)] = []
    private var writing = false
    private var waiting: CheckedContinuation<Bool, Never>?

    override init() {
        super.init()
        central = CBCentralManager(delegate: self, queue: .main)
    }

    func send(_ text: String) async -> Bool {
        await withCheckedContinuation { continuation in
            DispatchQueue.main.async { [weak self] in
                guard let self else { return continuation.resume(returning: false) }
                self.queue.append((text, continuation))
                self.ensure()
            }
        }
    }

    private func ensure() {
        guard let central, central.state == .poweredOn else {
            if central?.state == .unsupported || central?.state == .unauthorized { failAll() }
            return
        }
        if characteristic != nil {
            writeNext()
        } else if peripheral == nil {
            central.scanForPeripherals(withServices: [service], options: nil)
        }
    }

    private func failAll() {
        waiting?.resume(returning: false)
        waiting = nil
        for (_, continuation) in queue {
            continuation.resume(returning: false)
        }
        queue.removeAll()
        peripheral?.delegate = nil
        peripheral = nil
        characteristic = nil
        writing = false
    }

    func centralManagerDidUpdateState(_ central: CBCentralManager) {
        ensure()
    }

    func centralManager(_ central: CBCentralManager, didDiscover peripheral: CBPeripheral,
                        advertisementData: [String: Any], rssi RSSI: NSNumber) {
        guard self.peripheral == nil else { return }
        central.stopScan()
        self.peripheral = peripheral
        peripheral.delegate = self
        central.connect(peripheral, options: nil)
    }

    func centralManager(_ central: CBCentralManager, didConnect peripheral: CBPeripheral) {
        peripheral.discoverServices([service])
    }

    func centralManager(_ central: CBCentralManager, didFailToConnect peripheral: CBPeripheral, error: Error?) {
        failAll()
    }

    func centralManager(_ central: CBCentralManager, didDisconnectPeripheral peripheral: CBPeripheral, error: Error?) {
        self.peripheral = nil
        characteristic = nil
        failAll()
    }

    func peripheral(_ peripheral: CBPeripheral, didDiscoverServices error: Error?) {
        guard let service = peripheral.services?.first(where: { $0.uuid == self.service }) else {
            return failAll()
        }
        peripheral.discoverCharacteristics([notification], for: service)
    }

    func peripheral(_ peripheral: CBPeripheral, didDiscoverCharacteristicsFor service: CBService, error: Error?) {
        guard let characteristic = service.characteristics?.first(where: { $0.uuid == self.notification }) else {
            return failAll()
        }
        self.characteristic = characteristic
        writeNext()
    }

    private func writeNext() {
        guard !writing, let peripheral, let characteristic, !queue.isEmpty else { return }
        let (text, continuation) = queue.removeFirst()
        var bytes = Array(text.utf8.prefix(32))
        bytes += Array(repeating: 0, count: 80 - bytes.count)
        writing = true
        waiting = continuation
        peripheral.writeValue(Data(bytes), for: characteristic, type: .withResponse)
    }

    func peripheral(_ peripheral: CBPeripheral, didWriteValueFor characteristic: CBCharacteristic, error: Error?) {
        writing = false
        waiting?.resume(returning: error == nil)
        waiting = nil
        writeNext()
    }
}
