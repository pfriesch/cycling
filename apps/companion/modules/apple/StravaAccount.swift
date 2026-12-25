import AuthenticationServices
import Foundation
import Security
import UIKit

/// The rider's Strava account, through an API application of their own: its
/// client id and secret and the refresh token live in the Keychain, on this
/// iPhone only. `get` fetches one API path for the data module, which knows
/// what to ask for (`data/src/segments.rs`).
@MainActor
final class StravaAccount: NSObject, ASWebAuthenticationPresentationContextProviding {
    static let shared = StravaAccount()

    private struct Said: LocalizedError {
        let errorDescription: String?
        init(_ words: String) { errorDescription = words }
    }

    private struct Kept: Codable {
        var id: String
        var secret: String
        var refresh: String
    }

    private struct Token: Decodable {
        var access_token: String
        var refresh_token: String
        var expires_at: TimeInterval
    }

    /// Strava moves the API to `www.api-v3.strava.com` and ends this address on 1 June 2027.
    private static let api = "https://www.strava.com/api/v3"
    private static let tokens = "https://www.strava.com/oauth/token"
    /// `localhost` is a callback domain Strava allows every application.
    private static let callback = "vanaride://localhost/strava"
    private static let limit = 8 * 1024 * 1024

    private var access: (token: String, until: Date)?
    private var signIn: ASWebAuthenticationSession?
    private var waiting: CheckedContinuation<URL, Error>?

    nonisolated static func answer(_ request: [String: Any], reply: ExactReply) {
        Task { @MainActor in
            do {
                reply.send(try await shared.run(request))
            } catch ASWebAuthenticationSessionError.canceledLogin {
                reply.fail("Strava sign-in was cancelled.")
            } catch {
                reply.fail(error.localizedDescription)
            }
        }
    }

    private func run(_ request: [String: Any]) async throws -> [String: Any] {
        switch request["act"] as? String {
        case "state":
            break
        case "connect":
            guard let id = request["id"] as? String, let secret = request["secret"] as? String, !id.isEmpty, !secret.isEmpty else {
                throw Said("Enter the client ID and the client secret.")
            }
            try await connect(id: id, secret: secret)
        case "forget":
            access = nil
            SecItemDelete(Self.item as CFDictionary)
        case "get":
            guard let path = request["path"] as? String, path.hasPrefix("/") else { throw Said("Strava needs a path") }
            return ["text": try await get(path)]
        default:
            throw Said("unknown Strava request")
        }
        return ["connected": Self.kept() != nil]
    }

    private func connect(id: String, secret: String) async throws {
        let state = UUID().uuidString
        var page = URLComponents(string: "https://www.strava.com/oauth/mobile/authorize")!
        page.queryItems = [
            URLQueryItem(name: "client_id", value: id),
            URLQueryItem(name: "redirect_uri", value: Self.callback),
            URLQueryItem(name: "response_type", value: "code"),
            URLQueryItem(name: "approval_prompt", value: "auto"),
            // Starred segments; and the rider's own efforts on them.
            URLQueryItem(name: "scope", value: "read,read_all,activity:read_all"),
            URLQueryItem(name: "state", value: state),
        ]
        guard let url = page.url else { throw Said("That client ID is not valid.") }
        let back: URL = try await withCheckedThrowingContinuation { continuation in
            answered(.failure(CancellationError()))
            waiting = continuation
            let session = ASWebAuthenticationSession(url: url, callbackURLScheme: "vanaride") { @Sendable url, error in
                let result: Result<URL, Error> = url.map { .success($0) } ?? .failure(error ?? Said("Strava sent no answer."))
                Task { @MainActor in StravaAccount.shared.answered(result) }
            }
            session.presentationContextProvider = self
            signIn = session
            if !session.start() {
                answered(.failure(Said("The Strava sign-in page did not open.")))
            }
        }
        signIn = nil
        let answer = URLComponents(url: back, resolvingAgainstBaseURL: false)?.queryItems ?? []
        func value(_ name: String) -> String? { answer.first { $0.name == name }?.value }
        guard value("state") == state, let code = value("code") else { throw Said("Strava did not allow access.") }
        try await token(id: id, secret: secret, ["grant_type": "authorization_code", "code": code])
    }

    /// Resumes the sign-in once, whoever answers first.
    private func answered(_ result: Result<URL, Error>) {
        waiting?.resume(with: result)
        waiting = nil
    }

    /// Strava replaces the refresh token as it answers, so keep the new one.
    private func token(id: String, secret: String, _ grant: [String: String]) async throws {
        var form = URLComponents()
        form.queryItems = (["client_id": id, "client_secret": secret].merging(grant) { $1 }).map { URLQueryItem(name: $0, value: $1) }
        var request = URLRequest(url: URL(string: Self.tokens)!)
        request.httpMethod = "POST"
        request.setValue("application/x-www-form-urlencoded", forHTTPHeaderField: "Content-Type")
        request.httpBody = form.percentEncodedQuery?.replacingOccurrences(of: "+", with: "%2B").data(using: .utf8)
        let (data, response) = try await URLSession.shared.data(for: request)
        guard (response as? HTTPURLResponse)?.statusCode == 200 else {
            throw Said("Strava refused the sign-in. Check the client ID and secret, then connect again.")
        }
        let token = try JSONDecoder().decode(Token.self, from: data)
        try Self.keep(Kept(id: id, secret: secret, refresh: token.refresh_token))
        access = (token.access_token, Date(timeIntervalSince1970: token.expires_at))
    }

    private func get(_ path: String) async throws -> String {
        guard let kept = Self.kept() else { throw Said("Connect Strava first.") }
        if (access?.until ?? .distantPast) < Date().addingTimeInterval(60) {
            try await token(id: kept.id, secret: kept.secret, ["grant_type": "refresh_token", "refresh_token": kept.refresh])
        }
        guard let access, let url = URL(string: Self.api + path) else { throw Said("Strava needs a path") }
        var request = URLRequest(url: url)
        request.setValue("Bearer \(access.token)", forHTTPHeaderField: "Authorization")
        let (data, response) = try await URLSession.shared.data(for: request)
        switch (response as? HTTPURLResponse)?.statusCode ?? 0 {
        case 200: break
        case 401:
            self.access = nil
            throw Said("Strava no longer allows access. Connect again.")
        case 402, 403: throw Said("Strava refused. Its API needs a Strava subscription.")
        case 404: return "null"
        case 429: throw Said("Strava allows no more requests for now. Try again in 15 minutes.")
        case let status: throw Said("Strava answered \(status).")
        }
        guard data.count <= Self.limit, let text = String(data: data, encoding: .utf8) else { throw Said("Strava's answer did not read.") }
        return text
    }

    func presentationAnchor(for _: ASWebAuthenticationSession) -> ASPresentationAnchor {
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        return scenes.flatMap(\.windows).first(where: \.isKeyWindow) ?? ASPresentationAnchor()
    }

    private static let item: [CFString: Any] = [
        kSecClass: kSecClassGenericPassword,
        kSecAttrService: "tornante.strava",
        kSecAttrAccount: "account",
    ]

    private static func kept() -> Kept? {
        var found: CFTypeRef?
        let query = item.merging([kSecReturnData: true, kSecMatchLimit: kSecMatchLimitOne]) { $1 }
        guard SecItemCopyMatching(query as CFDictionary, &found) == errSecSuccess, let data = found as? Data else { return nil }
        return try? JSONDecoder().decode(Kept.self, from: data)
    }

    private static func keep(_ kept: Kept) throws {
        let value: [CFString: Any] = [
            kSecValueData: try JSONEncoder().encode(kept),
            kSecAttrAccessible: kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
        ]
        var status = SecItemUpdate(item as CFDictionary, value as CFDictionary)
        if status == errSecItemNotFound {
            status = SecItemAdd(item.merging(value) { $1 } as CFDictionary, nil)
        }
        guard status == errSecSuccess else { throw Said("Could not keep the Strava sign-in.") }
    }
}
