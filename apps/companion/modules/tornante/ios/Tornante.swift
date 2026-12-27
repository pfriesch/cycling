import BackgroundTasks
import ExactAppModules
import struct ExactModules.CallContext
import Foundation
import Security
import UIKit
import TornanteCore

typealias Object = [String: Any]

private enum Secrets {
    static func query(_ name: String) -> Object {
        [kSecClass as String: kSecClassGenericPassword,
         kSecAttrService as String: "com.pfriesch.tornante", kSecAttrAccount as String: name]
    }

    static func load() throws -> Object {
        var secrets = Object()
        for key in ["vana.bond", "vana.cloud"] {
            var q = query(key), value: CFTypeRef?
            q[kSecReturnData as String] = true
            let status = SecItemCopyMatching(q as CFDictionary, &value)
            if status == errSecItemNotFound { continue }
            guard status == errSecSuccess, let bytes = value as? Data,
                  let text = String(data: bytes, encoding: .utf8) else { throw CocoaError(.fileReadNoPermission) }
            secrets[key] = text
        }
        return secrets
    }

    static func save(_ writes: Object) throws {
        for (key, value) in writes {
            let q = query(key)
            var status: OSStatus
            if let encoded = value as? String, let bytes = Data(base64Encoded: encoded) {
                let set: Object = [kSecValueData as String: bytes,
                                   kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly]
                status = SecItemUpdate(q as CFDictionary, set as CFDictionary)
                if status == errSecItemNotFound {
                    status = SecItemAdd(q.merging(set) { _, v in v } as CFDictionary, nil)
                }
            } else if value is NSNull {
                status = SecItemDelete(q as CFDictionary)
                if status == errSecItemNotFound { continue }
            } else { throw CocoaError(.coderInvalidValue) }
            guard status == errSecSuccess else { throw CocoaError(.fileWriteNoPermission) }
        }
    }
}

// iOS can start us for Bluetooth or a refresh before Exact creates a view.
// All sessions share the one central, URLSession and writer of sync.json.
@_cdecl("tornante_launch")
@MainActor public func launchTornante() {
    Phone.shared.launch()
}

@MainActor final class Phone {
    static let shared = Phone()
    private let refresh = "com.pfriesch.tornante.workout"
    weak var view: TornanteModule?
    private let link = Link()
    private var core: OpaquePointer?
    private var pendingSecrets: Object?
    private var tasks = [String: Task<Data, Error>]()
    private lazy var transfers = Transfers(owner: self)
    private init() {
        link.owner = self
        link.start()
        transfers.start()
    }

    func launch() {
        let scheduler = BGTaskScheduler.shared
        scheduler.register(forTaskWithIdentifier: refresh, using: .main) { task in
            MainActor.assumeIsolated {
                self.schedule()
                let work = Task {
                    let synced = try? await self.run("pass", ["cloud"])
                    guard !Task.isCancelled else { return }
                    task.expirationHandler = nil
                    task.setTaskCompleted(success: synced != nil)
                    self.changed()
                }
                task.expirationHandler = {
                    Task { @MainActor in
                        guard task.expirationHandler != nil else { return }
                        task.expirationHandler = nil
                        work.cancel()
                        task.setTaskCompleted(success: false)
                    }
                }
            }
        }
        schedule()
        Task { _ = try? await run("device", [TimeZone.current.secondsFromGMT() / 60]) }
    }

    private func schedule() {
        let request = BGAppRefreshTaskRequest(identifier: refresh)
        request.earliestBeginDate = Date(timeIntervalSinceNow: 900)
        try? BGTaskScheduler.shared.submit(request)
    }

    func changed() { view?.changed() }

    func wake(_ reason: String) {
        Task {
            _ = try? await run("note", ["wake " + reason])
            _ = try? await run("pass", ["wake"])
            changed()
        }
    }

    func uploaded(_ id: String, _ status: Int) {
        Task {
            _ = try? await run("uploaded", [id, (200..<300).contains(status), [status]])
            changed()
        }
    }

    // A replacement may arrive before the first call finishes. Keep completions
    // in order for each source while a hold or upload can still join a pass.
    func run(_ source: String, _ args: [Any] = [], cancelWithCaller: Bool = true) async throws -> Data {
        let previous = tasks[source]
        let task = Task {
            _ = await previous?.result
            return try await drive(source, args)
        }
        tasks[source] = task
        defer { if tasks[source] == task { tasks[source] = nil } }
        if !cancelWithCaller {
            defer { if Task.isCancelled { changed() } }
            return try await task.value
        }
        return try await withTaskCancellationHandler {
            try await task.value
        } onCancel: { task.cancel() }
    }

    private func flushSecrets() throws {
        guard let pendingSecrets else { return }
        try Secrets.save(pendingSecrets)
        self.pendingSecrets = nil
    }

    private func drive(_ source: String, _ args: [Any]) async throws -> Data {
        func json(_ object: Object) throws -> String {
            String(decoding: try JSONSerialization.data(withJSONObject: object), as: UTF8.self)
        }
        var input: Object = ["source": source, "args": args]
        while true {
            try Task.checkCancellation()
            try flushSecrets()
            if core == nil { core = tornante_open(try json(Secrets.load())) }
            guard let core, let text = tornante_step(core, try json(input)),
                  let step = try JSONSerialization.jsonObject(with: Data(bytes: text, count: strlen(text))) as? Object
            else { throw CocoaError(.coderReadCorrupt) }
            pendingSecrets = step["secrets"] as? Object
            try flushSecrets()
            if let result = step["result"] as? String { return Data(result.utf8) }
            if let error = step["error"] as? String {
                throw NSError(domain: "Tornante", code: 1, userInfo: [NSLocalizedDescriptionKey: error])
            }
            do { input["reply"] = try await perform(step) }
            catch { input["reply"] = ["error": error.localizedDescription] }
        }
    }

    private func perform(_ step: Object) async throws -> Object {
        if let storage = step["storage"] as? Object, let args = storage["args"] as? Object {
            let url = try Self.file(args["path"])
            if storage["op"] as? String == "fs.readFile" {
                do { return ["storage": ["base64": try Data(contentsOf: url).base64EncodedString()]] }
                catch CocoaError.fileReadNoSuchFile { return ["storage": ["error": "ENOENT"]] }
            }
            guard let encoded = args["bytes"] as? String, let bytes = Data(base64Encoded: encoded) else {
                throw CocoaError(.coderReadCorrupt)
            }
            try bytes.write(to: url, options: .atomic)
            return ["storage": NSNull()]
        }
        if let http = step["http"] as? Object {
            var request = try Self.request(http)
            for pair in http["headers"] as? [[String]] ?? [] where pair.count == 2 {
                request.setValue(pair[1], forHTTPHeaderField: pair[0])
            }
            let response: (Data, URLResponse)
            if let path = http["bodyFrom"] as? String {
                response = try await URLSession.shared.upload(for: request, fromFile: Self.file(path))
            } else { response = try await URLSession.shared.data(for: request) }
            guard let status = response.1 as? HTTPURLResponse else { throw URLError(.badServerResponse) }
            return ["status": status.statusCode, "etag": status.value(forHTTPHeaderField: "ETag") ?? "",
                    "base64": response.0.base64EncodedString()]
        }
        guard let native = step["native"] as? Object else { throw CocoaError(.coderReadCorrupt) }
        if let args = native["args"] as? Object, let id = args["id"] as? String {
            try await transfers.apply(id, request: (args["requests"] as? [Object])?.first)
            return ["native": ["id": id]]
        }
        return try await withCheckedThrowingContinuation { continuation in
            link.later(native, reply: ExactReply { reply in
                switch reply {
                case .success(let fields): continuation.resume(returning: ["native": fields])
                case .failure(let error): continuation.resume(throwing: error)
                }
            })
        }
    }

    static func request(_ fields: Object) throws -> URLRequest {
        guard let address = fields["url"] as? String, let url = URL(string: address),
              url.scheme == "https", url.host == "sync.cycling.computer" else { throw URLError(.badURL) }
        var request = URLRequest(url: url)
        request.httpMethod = fields["method"] as? String
        if let ms = fields["timeout"] as? Double { request.timeoutInterval = ms / 1000 }
        return request
    }

    static func file(_ path: Any?) throws -> URL {
        guard let path = path as? String else { throw CocoaError(.fileReadInvalidFileName) }
        let parts = path.split(separator: "/", omittingEmptySubsequences: false).map(String.init)
        guard !path.contains("\\"), !path.contains("%") else { throw CocoaError(.fileReadInvalidFileName) }
        if parts.first == "doc:" {
            guard parts.count >= 2 else { throw CocoaError(.fileReadInvalidFileName) }
            let rest = parts[1...]
            guard rest.allSatisfy({ !$0.isEmpty && $0 != "." && $0 != ".." }) else { throw CocoaError(.fileReadInvalidFileName) }
            let directory = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
            return rest.reduce(directory) { $0.appendingPathComponent($1) }
        }
        guard parts.count >= 3, parts[0] == "app:" else { throw CocoaError(.fileReadInvalidFileName) }
        let directory: URL
        switch parts[1] {
        case "data":
            directory = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
                .appending(path: "exact/com.pfriesch.tornante/data")
        case "cache":
            directory = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0]
        case "tmp":
            directory = URL(fileURLWithPath: NSTemporaryDirectory(), isDirectory: true)
        default:
            throw CocoaError(.fileReadInvalidFileName)
        }
        let rest = parts[2...]
        guard rest.allSatisfy({ !$0.isEmpty && $0 != "." && $0 != ".." }) else { throw CocoaError(.fileReadInvalidFileName) }
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        return rest.reduce(directory) { $0.appendingPathComponent($1) }
    }
}

final class TornanteModule: ExactModule {
    private var revision = 0.0
    private var stream: AsyncStream<Double>.Continuation?

    func changes(context: CallContext) -> AsyncStream<Double> {
        Phone.shared.view = self
        return AsyncStream(bufferingPolicy: .bufferingNewest(1)) { output in
            stream?.finish()
            stream = output
            output.yield(revision)
        }
    }

    func changed() {
        revision += 1
        stream?.yield(revision)
    }

    override func destroy() {
        stream?.finish()
        if Phone.shared.view === self { Phone.shared.view = nil }
    }

    private func call<T: Decodable>(_ name: String, _ args: [Any] = []) async throws -> T {
        let syncing = name == "pass" || name == "hold" || name == "upload"
        let data = try await Phone.shared.run(name, args, cancelWithCaller: !syncing)
        return try JSONDecoder().decode(T.self, from: data)
    }

    func readDevice(context: CallContext, args: LocalTornante_ReadDeviceArgs) async throws -> Device { try await call("device", [args.offset]) }
    func readRides(context: CallContext, args: LocalTornante_ReadRidesArgs) async throws -> Rides { try await call("rides", [args.offset]) }
    func readToday(context: CallContext, args: LocalTornante_ReadTodayArgs) async throws -> Today { try await call("today") }
    func readWifi(context: CallContext, args: LocalTornante_ReadWifiArgs) async throws -> Wifi { try await call("wifi") }
    func look(context: CallContext, args: LocalTornante_LookArgs) async throws -> Device { try await call("look") }
    func unpair(context: CallContext, args: LocalTornante_UnpairArgs) async throws -> Device { try await call("unpair") }
    func pass(context: CallContext, args: LocalTornante_PassArgs) async throws -> Device { try await call("pass", [args.why]) }
    func hold(context: CallContext, args: LocalTornante_HoldArgs) async throws -> Device { try await call("hold", [args.active]) }
    func upload(context: CallContext, args: LocalTornante_UploadArgs) async throws -> Device { try await call("upload") }
    func reportUploaded(context: CallContext, args: LocalTornante_ReportUploadedArgs) async throws -> Device { try await call("uploaded", [args.id,args.ok,args.statuses]) }
    func note(context: CallContext, args: LocalTornante_NoteArgs) async throws -> Device { try await call("note", [args.text]) }
    func findComputer(context: CallContext, args: LocalTornante_FindComputerArgs) async throws -> Outcome { try await call("find") }
    func cloud(context: CallContext, args: LocalTornante_CloudArgs) async throws -> Outcome { try await call("cloud", [args.token]) }
    func scan(context: CallContext, args: LocalTornante_ScanArgs) async throws -> Outcome { try await call("scan") }
    func joinNetwork(context: CallContext, args: LocalTornante_JoinNetworkArgs) async throws -> Joined { try await call("join", [args.ssid, args.password]) }
    func forget(context: CallContext, args: LocalTornante_ForgetArgs) async throws -> Outcome { try await call("forget") }
    func readProfile(context: CallContext, args: LocalTornante_ReadProfileArgs) async throws -> Profile { try await call("profile") }
    func readStatus(context: CallContext, args: LocalTornante_ReadStatusArgs) async throws -> Status { try await call("status") }
    func readCourse(context: CallContext, args: LocalTornante_ReadCourseArgs) async throws -> Course { try await call("course") }
    func readHistory(context: CallContext, args: LocalTornante_ReadHistoryArgs) async throws -> History { try await call("history") }
    func readStats(context: CallContext, args: LocalTornante_ReadStatsArgs) async throws -> Stats { try await call("stats", [args.range, args.now]) }
    func readCalendar(context: CallContext, args: LocalTornante_ReadCalendarArgs) async throws -> Calendar { try await call("calendar", [args.month, args.now]) }
    func readPmc(context: CallContext, args: LocalTornante_ReadPmcArgs) async throws -> Pmc { try await call("pmc", [args.now]) }
    func readAnalysis(context: CallContext, args: LocalTornante_ReadAnalysisArgs) async throws -> ActivityDetail { try await call("analysis", [args.id]) }
    func readStory(context: CallContext, args: LocalTornante_ReadStoryArgs) async throws -> Story { try await call("story", [args.id]) }
    func readExposure(context: CallContext, args: LocalTornante_ReadExposureArgs) async throws -> Exposure { try await call("exposure", [args.kind]) }
    func readScreen(context: CallContext, args: LocalTornante_ReadScreenArgs) async throws -> Screen { try await call("screen", [args.name]) }
    func readMapCatalogue(context: CallContext, args: LocalTornante_ReadMapCatalogueArgs) async throws -> MapCatalogue { try await call("mapCatalogue", [args.url]) }
    func readAppSettings(context: CallContext, args: LocalTornante_ReadAppSettingsArgs) async throws -> Settings { try await call("appSettings") }
    func readPlaces(context: CallContext, args: LocalTornante_ReadPlacesArgs) async throws -> SavedPlaces { try await call("places") }
    func readClimbs(context: CallContext, args: LocalTornante_ReadClimbsArgs) async throws -> ClimbPlans { try await call("climbs") }
    func readSensors(context: CallContext, args: LocalTornante_ReadSensorsArgs) async throws -> Sensors { try await call("sensors") }
    func readNearby(context: CallContext, args: LocalTornante_ReadNearbyArgs) async throws -> Nearby { try await call("nearby") }
    func savePlace(context: CallContext, args: LocalTornante_SavePlaceArgs) async throws -> Outcome { try await call("savePlace", [args.name,args.lat,args.lon,args.kind]) }
    func deletePlace(context: CallContext, args: LocalTornante_DeletePlaceArgs) async throws -> Outcome { try await call("deletePlace", [args.index]) }
    func useSavedPlace(context: CallContext, args: LocalTornante_UseSavedPlaceArgs) async throws -> Outcome { try await call("usePlace", [args.index]) }
    func saveClimb(context: CallContext, args: LocalTornante_SaveClimbArgs) async throws -> Outcome { try await call("saveClimb", [args.name,args.lat,args.lon,args.length,args.gain,args.category]) }
    func deleteClimb(context: CallContext, args: LocalTornante_DeleteClimbArgs) async throws -> Outcome { try await call("deleteClimb", [args.index]) }
    func downloadClimbPlan(context: CallContext, args: LocalTornante_DownloadClimbPlanArgs) async throws -> Outcome { try await call("downloadClimbPlan", [args.url]) }
    func useClimbPlan(context: CallContext, args: LocalTornante_UseClimbPlanArgs) async throws -> Outcome { try await call("useClimb", [args.index]) }
    func saveRider(context: CallContext, args: LocalTornante_SaveRiderArgs) async throws -> Profile { try await call("saveRider", [args.sex,args.birth,args.height,args.weight,args.maxHr,args.ftp,args.lthr]) }
    func saveBike(context: CallContext, args: LocalTornante_SaveBikeArgs) async throws -> Profile { try await call("saveBike", [args.id,args.name,args.weight,args.wheel]) }
    func activateBike(context: CallContext, args: LocalTornante_ActivateBikeArgs) async throws -> Profile { try await call("activateBike", [args.id]) }
    func removeBike(context: CallContext, args: LocalTornante_RemoveBikeArgs) async throws -> Profile { try await call("removeBike", [args.id]) }
    func saveMode(context: CallContext, args: LocalTornante_SaveModeArgs) async throws -> Profile { try await call("saveMode", [args.id,args.name,args.color,args.icon]) }
    func activateMode(context: CallContext, args: LocalTornante_ActivateModeArgs) async throws -> Profile { try await call("activateMode", [args.id]) }
    func removeMode(context: CallContext, args: LocalTornante_RemoveModeArgs) async throws -> Profile { try await call("removeMode", [args.id]) }
    func saveModeSettings(context: CallContext, args: LocalTornante_SaveModeSettingsArgs) async throws -> Outcome { try await call("saveModeSettings", [args.name,args.color,args.icon]) }
    func loadCourse(context: CallContext, args: LocalTornante_LoadCourseArgs) async throws -> Outcome { try await call("loadCourse", [args.path]) }
    func uploadMap(context: CallContext, args: LocalTornante_UploadMapArgs) async throws -> Outcome { try await call("uploadMap", [args.path]) }
    func downloadMap(context: CallContext, args: LocalTornante_DownloadMapArgs) async throws -> Outcome { try await call("downloadMap", [args.url]) }
    func requestNotificationForwarding(context: CallContext, args: LocalTornante_RequestNotificationForwardingArgs) async throws -> Outcome { try await call("requestNotifications") }
    func notificationSettings(context: CallContext, args: LocalTornante_NotificationSettingsArgs) async throws -> Outcome { try await call("notificationSettings") }
    func sendTestNotification(context: CallContext, args: LocalTornante_SendTestNotificationArgs) async throws -> Outcome { try await call("sendTestNotification") }
    func clearCourse(context: CallContext, args: LocalTornante_ClearCourseArgs) async throws -> Outcome { try await call("clearCourse") }
    func clearRides(context: CallContext, args: LocalTornante_ClearRidesArgs) async throws -> Outcome { try await call("clearRides") }
    func saveScreen(context: CallContext, args: LocalTornante_SaveScreenArgs) async throws -> Outcome { try await call("saveScreen", [args.revision,args.nodes,args.leafKind,args.hero,args.index,args.id,args.arg]) }
    func editScreen(context: CallContext, args: LocalTornante_EditScreenArgs) async throws -> Outcome { try await call("editScreen", [args.revision,args.nodes,args.leafKind,args.hero,args.rowKind,args.colKind,args.stackKind,args.op,args.index,args.a,args.b]) }
    func resetScreen(context: CallContext, args: LocalTornante_ResetScreenArgs) async throws -> Outcome { try await call("resetScreen", [args.revision]) }
    func saveSetting(context: CallContext, args: LocalTornante_SaveSettingArgs) async throws -> Outcome { try await call("saveSetting", [args.field,args.value]) }
    func searchForSensors(context: CallContext, args: LocalTornante_SearchForSensorsArgs) async throws -> Outcome { try await call("searchSensors") }
    func stopSensors(context: CallContext, args: LocalTornante_StopSensorsArgs) async throws -> Outcome { try await call("stopSensors") }
    func connectSavedSensor(context: CallContext, args: LocalTornante_ConnectSavedSensorArgs) async throws -> Outcome { try await call("connectSensor", [args.kind,args.number,args.transmission]) }
    func forgetSavedSensor(context: CallContext, args: LocalTornante_ForgetSavedSensorArgs) async throws -> Outcome { try await call("forgetSensor", [args.kind,args.number,args.transmission]) }
    func calibratePowerMeter(context: CallContext, args: LocalTornante_CalibratePowerMeterArgs) async throws -> Outcome { try await call("calibrateMeter") }
    func resetFactory(context: CallContext, args: LocalTornante_ResetFactoryArgs) async throws -> Outcome { try await call("factoryReset") }
    func downloadFit(context: CallContext, args: LocalTornante_DownloadFitArgs) async throws -> Fit {
        let fit: Fit = try await call("fit", [args.id, args.file])
        return try await self.context.present(context) { presenter, reply in
            let sheet = UIActivityViewController(activityItems: [try Phone.file(fit.path)], applicationActivities: nil)
            sheet.completionWithItemsHandler = { _, _, _, error in
                if let error { reply.fail(error) } else { reply.send(fit) }
            }
            presenter.present(sheet, animated: true)
            return { sheet.dismiss(animated: false) }
        }
    }
}
