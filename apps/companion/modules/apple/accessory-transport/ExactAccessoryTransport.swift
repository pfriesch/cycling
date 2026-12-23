import AccessoryTransportExtension
import CoreBluetooth
import ExtensionFoundation
import Foundation

/// Forwards the system's encrypted notification payloads to the C606 over
/// the authenticated notification characteristic. The C606 decrypts them with
/// the HPKE session established by the security extension.
@main
struct ExactAccessoryTransport: AccessoryTransportAppExtension {
    func accept(sessionRequest: AccessoryTransportSession.Request) -> AccessoryTransportSession.Request.Decision {
        sessionRequest.accept { TransportHandler(session: sessionRequest.session) }
    }
}

final class TransportHandler: AccessoryTransportSession.EventHandler {
    private let session: AccessoryTransportSession
    private let link = AppleLink()

    init(session: AccessoryTransportSession) {
        self.session = session
    }

    func messageReceived(_ message: TransportMessage, completion: @escaping @Sendable (AccessoryMessage.Result) -> Void) {
        Task { [weak self] in
            guard let self else {
                completion(.failure(.transportFailed))
                return
            }
            guard await self.link.connect() != nil else {
                completion(.failure(.transportUnavailable))
                return
            }
            var envelope = Data([3, UInt8(min(message.data.count, 255))])
            envelope.append(message.data.prefix(255))
            let sent = await self.link.write(envelope)
            completion(sent ? .success : .failure(.transportUnavailable))
        }
    }

    func sessionInvalidated(error: AccessoryTransportSession.Error?) {}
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
