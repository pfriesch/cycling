import AccessoryTransportExtension
import CoreBluetooth
import CryptoKit
import ExtensionFoundation
import Foundation

/// Key exchange for Accessory Notifications. The extension generates the
/// P-256 key pair locally, writes the private key and Bluetooth identifier to
/// the C606, sends the public key to the system, and forwards the system's
/// encapsulated key to the C606 over the authenticated notification
/// characteristic.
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
    private let link = AppleLink()
    private var identifier: String?

    init(session: AccessorySecuritySession) {
        self.session = session
        Task { [weak self] in await self?.start() }
    }

    private func start() async {
        guard let identifier = await link.connect() else {
            session.cancel(error: .unsupported)
            return
        }
        self.identifier = identifier
        let key = P256.KeyAgreement.PrivateKey()
        let privateKey = key.rawRepresentation
        let idBytes = Data(identifier.utf8)
        var payload = Data([UInt8(idBytes.count)])
        payload.append(idBytes)
        payload.append(privateKey)
        var envelope = Data([1, UInt8(payload.count)])
        envelope.append(payload)
        guard await link.write(envelope) else {
            session.cancel(error: .unsupported)
            return
        }
        let message = SecurityMessage(
            keyType: .publicKey,
            cipherSuite: .p256,
            version: .version1,
            key: key.publicKey.rawRepresentation,
            identifier: identifier
        )
        do {
            try session.sendSecurityMessage(message)
        } catch {
            session.cancel(error: .invalidated)
        }
    }

    func messageReceived(_ message: SecurityMessage, completion: @escaping @Sendable (AccessoryMessage.Result) -> Void) {
        guard message.keyType == .encapsulatedKey else {
            completion(.failure(.transportFailed))
            return
        }
        Task { [weak self] in
            guard let self else {
                completion(.failure(.transportFailed))
                return
            }
            var envelope = Data([2, UInt8(message.key.count)])
            envelope.append(message.key)
            let sent = await self.link.write(envelope)
            completion(sent ? .success : .failure(.transportUnavailable))
        }
    }

    func sessionInvalidated(error: AccessorySecuritySession.Error?) {}
}

/// Minimal CoreBluetooth central for the Tornante sync service's authenticated
/// notification characteristic. Each extension target owns its own link.
final class AppleLink: NSObject, CBCentralManagerDelegate, CBPeripheralDelegate {
    private let service = CBUUID(string: "56414E41-0001-4C69-6E6B-C606C606C606")
    private let notification = CBUUID(string: "56414E41-0005-4C69-6E6B-C606C606C606")
    private var central: CBCentralManager?
    private var peripheral: CBPeripheral?
    private var characteristic: CBCharacteristic?
    private var identifier: String?
    private var ready: [CheckedContinuation<String?, Never>] = []
    private var queue: [(Data, CheckedContinuation<Bool, Never>)] = []
    private var writing: CheckedContinuation<Bool, Never>?

    override init() {
        super.init()
        central = CBCentralManager(delegate: self, queue: .main)
    }

    func connect() async -> String? {
        await withCheckedContinuation { continuation in
            if let identifier {
                continuation.resume(returning: identifier)
            } else {
                ready.append(continuation)
                ensure()
            }
        }
    }

    func write(_ data: Data) async -> Bool {
        await withCheckedContinuation { continuation in
            queue.append((data, continuation))
            ensure()
        }
    }

    private func ensure() {
        guard let central else { return }
        switch central.state {
        case .poweredOn:
            if characteristic != nil {
                writeNext()
            } else if peripheral == nil {
                central.scanForPeripherals(withServices: [service], options: nil)
            }
        case .unsupported, .unauthorized:
            fail()
        default:
            break
        }
    }

    private func fail() {
        for continuation in ready {
            continuation.resume(returning: nil)
        }
        ready.removeAll()
        writing?.resume(returning: false)
        writing = nil
        for (_, continuation) in queue {
            continuation.resume(returning: false)
        }
        queue.removeAll()
        peripheral?.delegate = nil
        peripheral = nil
        characteristic = nil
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
        fail()
    }

    func centralManager(_ central: CBCentralManager, didDisconnectPeripheral peripheral: CBPeripheral, error: Error?) {
        peripheral.delegate = nil
        self.peripheral = nil
        characteristic = nil
        fail()
    }

    func peripheral(_ peripheral: CBPeripheral, didDiscoverServices error: Error?) {
        guard let service = peripheral.services?.first(where: { $0.uuid == self.service }) else {
            return fail()
        }
        peripheral.discoverCharacteristics([notification], for: service)
    }

    func peripheral(_ peripheral: CBPeripheral, didDiscoverCharacteristicsFor service: CBService, error: Error?) {
        guard let characteristic = service.characteristics?.first(where: { $0.uuid == self.notification }) else {
            return fail()
        }
        self.characteristic = characteristic
        identifier = peripheral.identifier.uuidString
        for continuation in ready {
            continuation.resume(returning: identifier)
        }
        ready.removeAll()
        writeNext()
    }

    private func writeNext() {
        guard writing == nil, let peripheral, let characteristic, !queue.isEmpty else { return }
        let (data, continuation) = queue.removeFirst()
        var bytes = Array(data.prefix(80))
        bytes += Array(repeating: 0, count: 80 - bytes.count)
        writing = continuation
        peripheral.writeValue(Data(bytes), for: characteristic, type: .withResponse)
    }

    func peripheral(_ peripheral: CBPeripheral, didWriteValueFor characteristic: CBCharacteristic, error: Error?) {
        writing?.resume(returning: error == nil)
        writing = nil
        writeNext()
    }
}
