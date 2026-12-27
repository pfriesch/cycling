import CoreLocation
import ExactAppModules
import Foundation
import WeatherKit

/// Apple Weather's hourly wind at the places the bike computer named. WeatherKit
/// answers only an app signed with `com.apple.developer.weatherkit`; without it
/// every ask fails, and the data module logs why.
enum WindForecast {
    /// WeatherKit has no timeout of its own to set.
    private static let limit: TimeInterval = 8

    private struct Late: LocalizedError {
        var errorDescription: String? { "Apple Weather took too long" }
    }

    /// One entry a place, in order: when each hour begins, in Unix seconds, and its
    /// speed in km/h, gust (null where Apple has none) and the degrees it blows from.
    @MainActor
    static func answer(_ request: [String: Any], reply: ExactReply) {
        let places = request["places"] as? [[Double]] ?? []
        guard let hours = request["hours"] as? Int, hours > 0, places.allSatisfy({ $0.count == 2 }) else {
            return reply.fail("wind needs places and hours")
        }
        // Both ends run on the main actor: whichever is first replies.
        var replied = false
        func settle(_ result: Result<[[String: Any]], Error>) {
            guard !replied else { return }
            replied = true
            switch result {
            case .success(let wind): reply.send(["wind": wind])
            case .failure(let error): reply.fail("Apple Weather: \(error.localizedDescription)")
            }
        }
        let asking = Task { @MainActor in
            do {
                let wind = try await ask(places.map { CLLocation(latitude: $0[0], longitude: $0[1]) }, hours: hours)
                settle(.success(wind))
            } catch {
                settle(.failure(error))
            }
        }
        Task { @MainActor in
            try? await Task.sleep(for: .seconds(limit))
            asking.cancel()
            settle(.failure(Late()))
        }
    }

    private static func ask(_ places: [CLLocation], hours: Int) async throws -> [[String: Any]] {
        let hour: TimeInterval = 3600
        let start = Date(timeIntervalSince1970: (Date().timeIntervalSince1970 / hour).rounded(.down) * hour)
        let end = start.addingTimeInterval(Double(hours) * hour)
        let forecasts = try await withThrowingTaskGroup(of: (Int, [HourWeather]).self) { group in
            for (index, place) in places.enumerated() {
                group.addTask {
                    let hourly = try await WeatherService.shared.weather(for: place, including: .hourly(startDate: start, endDate: end))
                    return (index, Array(hourly.forecast.prefix(hours)))
                }
            }
            var found = [[HourWeather]](repeating: [], count: places.count)
            for try await (index, hourly) in group { found[index] = hourly }
            return found
        }
        return forecasts.map { hourly in
            [
                "times": hourly.map { Int($0.date.timeIntervalSince1970) },
                "hours": hourly.map { hour -> [Any] in
                    let wind = hour.wind
                    let gust: Any = wind.gust.map { $0.converted(to: .kilometersPerHour).value } ?? NSNull()
                    return [wind.speed.converted(to: .kilometersPerHour).value, gust, wind.direction.converted(to: .degrees).value]
                },
            ]
        }
    }
}
