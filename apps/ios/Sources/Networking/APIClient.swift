import Foundation
import OSLog
import CheersContracts
import CheersSubmissionCore
import SwiftProtobuf

// MARK: - Errors

enum APIError: LocalizedError {
    case invalidBaseURL
    case unauthorized
    case recentAuthenticationRequired
    case http(status: Int, detail: String?)
    case transport(Error)
    case decoding(Error)
    case aiConsentRequired([AIDataDisclosure])
    case identityConfirmationCancelled

    var errorDescription: String? {
        switch self {
        case .invalidBaseURL:
            return "Invalid server URL."
        case .recentAuthenticationRequired:
            return "Confirm your identity to continue."
        case .unauthorized:
            return "Couldn't renew your session. Check your connection and try again."
        case .http(let status, let detail):
            if let detail, !detail.isEmpty { return detail }
            return "HTTP \(status)"
        case .transport(let err):
            return err.localizedDescription
        case .decoding:
            return "Unexpected server response."
        case .aiConsentRequired:
            return "Review the external AI data notice before sending this message."
        case .identityConfirmationCancelled:
            return "Identity confirmation was cancelled."
        }
    }
}

// MARK: - Client

/// Thin async/await REST client for the Cheers Rust gateway.
/// `baseURL` includes the `/api/v1` prefix (e.g. http://localhost:30080/api/v1).
struct APIClient: Sendable {
    /// Called with the rejected access token when the gateway answers an empty
    /// 401 (expired or revoked JWT). Returns a fresh token to retry once with,
    /// or nil when the session cannot be renewed.
    typealias Reauthenticate = @Sendable (_ rejectedToken: String) async -> String?
    /// Called when a security-sensitive request answers 428
    /// `recent_authentication_required`. Returns true once the user has confirmed
    /// their identity (the request is then retried once), false if they cancelled.
    typealias ConfirmIdentity = @Sendable () async -> Bool

    let baseURL: URL
    let token: String?
    let accountId: String?
    let submissionOutbox: SubmissionOutbox?
    private let reauthenticate: Reauthenticate?
    private let confirmIdentity: ConfirmIdentity?
    private let session: URLSession

    static let defaultSession: URLSession = {
        let config = URLSessionConfiguration.default
        config.timeoutIntervalForRequest = 30
        config.waitsForConnectivity = false
        return URLSession(configuration: config)
    }()
    private static let logger = Logger(subsystem: "app.cheers.ios", category: "HTTP")

    init(
        baseURL: URL,
        token: String?,
        session: URLSession = APIClient.defaultSession,
        accountId: String? = nil,
        submissionOutbox: SubmissionOutbox? = nil,
        reauthenticate: Reauthenticate? = nil,
        confirmIdentity: ConfirmIdentity? = nil
    ) {
        self.baseURL = baseURL
        self.accountId = accountId
        self.submissionOutbox = submissionOutbox
        self.token = token
        self.session = session
        self.reauthenticate = reauthenticate
        self.confirmIdentity = confirmIdentity
    }

    /// Normalizes user input like "localhost:30080" or a trailing-slash URL
    /// into a base URL ending in /api/v1 (no trailing slash).
    ///
    /// Credentials and bearer tokens must never traverse a clear-text network.
    /// Local HTTP remains available for simulator/local-development use only;
    /// every non-loopback server must use HTTPS.
    static func normalizeBaseURL(_ raw: String) -> URL? {
        var text = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return nil }
        if !text.lowercased().hasPrefix("http://") && !text.lowercased().hasPrefix("https://") {
            text = "http://" + text
        }
        while text.hasSuffix("/") { text.removeLast() }
        if !text.hasSuffix("/api/v1") {
            text += "/api/v1"
        }
        guard let url = URL(string: text),
              let scheme = url.scheme?.lowercased(),
              let host = url.host?.lowercased().trimmingCharacters(in: CharacterSet(charactersIn: "[]")),
              url.user == nil, url.password == nil, url.query == nil, url.fragment == nil,
              scheme == "https" || scheme == "http"
        else { return nil }

        if scheme == "http" {
            let isLoopback = host == "localhost" || host == "127.0.0.1" || host == "::1"
            guard isLoopback else { return nil }
        }
        var canonical = URLComponents(url: url, resolvingAgainstBaseURL: false)
        canonical?.scheme = scheme
        // URL.host can omit IPv6 brackets, while URLComponents.host requires
        // them. Retain the parsed authority instead of rebuilding it from URL.
        if let authority = canonical?.host { canonical?.host = authority.lowercased() }
        if (scheme == "https" && canonical?.port == 443) || (scheme == "http" && canonical?.port == 80) {
            canonical?.port = nil
        }
        return canonical?.url
    }

    /// Derives the websocket URL (ws(s)://host[:port]/ws) from the REST base.
    static func websocketURL(for baseURL: URL) -> URL? {
        guard var components = URLComponents(url: baseURL, resolvingAgainstBaseURL: false) else { return nil }
        components.scheme = baseURL.scheme == "https" ? "wss" : "ws"
        components.user = nil; components.password = nil
        components.query = nil; components.fragment = nil
        components.path = "/ws"
        return components.url
    }

    // MARK: Request plumbing

    private func makeRequest(
        _ method: String,
        _ path: String,
        query: [URLQueryItem] = [],
        body: Data? = nil,
        apiVersion: String? = nil
    ) throws -> URLRequest {
        guard var components = URLComponents(url: baseURL, resolvingAgainstBaseURL: false) else {
            throw APIError.invalidBaseURL
        }
        if let apiVersion {
            guard components.path.hasSuffix("/api/v1") else { throw APIError.invalidBaseURL }
            components.path = String(components.path.dropLast(2)) + apiVersion
        }
        components.path += path
        if !query.isEmpty {
            components.queryItems = query
        }
        guard let url = components.url else { throw APIError.invalidBaseURL }
        var request = URLRequest(url: url)
        request.httpMethod = method
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        if let token {
            request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        }
        request.httpBody = body
        return request
    }

    private func send(
        _ request: URLRequest,
        mayReauthenticate: Bool = true,
        mayConfirmIdentity: Bool = true
    ) async throws -> Data {
        let data: Data
        let response: URLResponse
        do {
            (data, response) = try await session.data(for: request)
        } catch is CancellationError {
            throw CancellationError()
        } catch let error as URLError where error.code == .cancelled {
            throw CancellationError()
        } catch {
            Self.logger.error(
                "HTTP \(request.httpMethod ?? "-", privacy: .public) \(request.url?.path ?? "-", privacy: .public) transport failure: \(error.localizedDescription, privacy: .public)"
            )
            throw APIError.transport(error)
        }
        guard let http = response as? HTTPURLResponse else {
            throw APIError.http(status: 0, detail: "no HTTP response")
        }
        let requestId = http.value(forHTTPHeaderField: "x-request-id") ?? "unavailable"
        Self.logger.info(
            "HTTP \(request.httpMethod ?? "-", privacy: .public) \(request.url?.path ?? "-", privacy: .public) -> \(http.statusCode) request_id=\(requestId, privacy: .public)"
        )
        guard (200..<300).contains(http.statusCode) else {
            if http.statusCode == 428, mayConfirmIdentity, let confirmIdentity,
               (try? JSONDecoder().decode(ErrorCodeBody.self, from: data))?.code
                   == "recent_authentication_required" {
                guard await confirmIdentity() else { throw APIError.identityConfirmationCancelled }
                return try await send(
                    request,
                    mayReauthenticate: mayReauthenticate,
                    mayConfirmIdentity: false
                )
            }
            if http.statusCode == 428,
               (try? JSONDecoder().decode(ApiErrorBody.self, from: data))?.code == "recent_authentication_required" {
                throw APIError.recentAuthenticationRequired
            }
            if http.statusCode == 428,
               let required = try? JSONDecoder().decode(AIConsentRequiredResponse.self, from: data),
               required.code == "ai_consent_required" {
                throw APIError.aiConsentRequired(required.disclosures)
            }
            // 401 means "session revoked/expired" only when the body is empty.
            // Authenticated management calls (change-password, 2FA enable/disable)
            // also use 401 for wrong credentials / codes — surface that detail.
            if http.statusCode == 401, let token {
                let detail = (try? JSONDecoder().decode(ApiErrorBody.self, from: data))?.detail
                if let detail, !detail.isEmpty {
                    throw APIError.http(status: 401, detail: detail)
                }
                if mayReauthenticate, let reauthenticate,
                   let fresh = await reauthenticate(token) {
                    var retry = request
                    retry.setValue("Bearer \(fresh)", forHTTPHeaderField: "Authorization")
                    return try await send(
                        retry,
                        mayReauthenticate: false,
                        mayConfirmIdentity: mayConfirmIdentity
                    )
                }
                throw APIError.unauthorized
            }
            if request.url?.path.contains("/api/v2/") == true {
                var options = SwiftProtobuf.JSONDecodingOptions(); options.ignoreUnknownFields = true
                if let envelope = try? CheersChatV2ErrorEnvelope(jsonUTF8Data: data, options: options), envelope.hasError {
                    throw SubmissionFailure(status: http.statusCode, code: envelope.error.code,
                                            message: envelope.error.message, details: data)
                }
                throw SubmissionFailure(status: http.statusCode, code: "UNEXPECTED_RESPONSE", message: "The send could not be confirmed.")
            }
            // AppError bodies are { "detail": "..." }; auth middleware 401s are empty.
            let errorBody = try? JSONDecoder().decode(ApiErrorBody.self, from: data)
            let detail = errorBody?.detail ?? errorBody?.message
                ?? String(data: data, encoding: .utf8)
            throw APIError.http(status: http.statusCode, detail: detail)
        }
        return data
    }

    private struct ErrorCodeBody: Decodable {
        let code: String?
    }

    private func decode<T: Decodable>(_ type: T.Type, from data: Data) throws -> T {
        do {
            return try JSONDecoder().decode(type, from: data)
        } catch {
            throw APIError.decoding(error)
        }
    }

    @discardableResult
    func getJSON<T: Decodable>(_ path: String, query: [URLQueryItem] = [], as type: T.Type) async throws -> T {
        let request = try makeRequest("GET", path, query: query)
        return try decode(type, from: try await send(request))
    }

    @discardableResult
    func postJSON<B: Encodable, T: Decodable>(_ path: String, body: B, as type: T.Type) async throws -> T {
        let data = try JSONEncoder().encode(body)
        let request = try makeRequest("POST", path, body: data)
        return try decode(type, from: try await send(request))
    }

    @discardableResult
    func patchJSON<B: Encodable, T: Decodable>(_ path: String, body: B, as type: T.Type) async throws -> T {
        let data = try JSONEncoder().encode(body)
        let request = try makeRequest("PATCH", path, body: data)
        return try decode(type, from: try await send(request))
    }

    @discardableResult
    func putJSON<B: Encodable, T: Decodable>(_ path: String, body: B, as type: T.Type) async throws -> T {
        let data = try JSONEncoder().encode(body)
        let request = try makeRequest("PUT", path, body: data)
        return try decode(type, from: try await send(request))
    }

    func postEmpty(_ path: String) async throws {
        let request = try makeRequest("POST", path, body: Data("{}".utf8))
        _ = try await send(request)
    }

    func postEmptyJSON<B: Encodable>(_ path: String, body: B) async throws {
        let data = try JSONEncoder().encode(body)
        let request = try makeRequest("POST", path, body: data)
        _ = try await send(request)
    }

    func deleteEmpty(_ path: String, query: [URLQueryItem] = []) async throws {
        let request = try makeRequest("DELETE", path, query: query)
        _ = try await send(request)
    }

    // MARK: Auth

    func login(
        login loginName: String,
        password: String,
        trustedDevice: String? = nil,
        deviceName: String? = nil
    ) async throws -> LoginResponse {
        // Unauthenticated call — token intentionally ignored by the server here.
        try await postJSON(
            "/auth/login",
            body: LoginRequest(
                login: loginName,
                password: password,
                trustedDevice: trustedDevice,
                deviceName: deviceName
            ),
            as: LoginResponse.self
        )
    }

    func authCapabilities(client: String = "ios") async throws -> AuthCapabilities {
        try await getJSON(
            "/auth/capabilities",
            query: [URLQueryItem(name: "client", value: client)],
            as: AuthCapabilities.self
        )
    }

    func forgotPassword(email: String) async throws {
        struct Body: Encodable { let email: String }
        _ = try await postJSON("/auth/forgot-password", body: Body(email: email), as: OkResponse.self)
    }

    func resetPassword(email: String, code: String, newPassword: String) async throws {
        struct Body: Encodable {
            let email: String
            let code: String
            let newPassword: String
            enum CodingKeys: String, CodingKey {
                case email, code
                case newPassword = "new_password"
            }
        }
        _ = try await postJSON(
            "/auth/reset-password",
            body: Body(email: email, code: code, newPassword: newPassword),
            as: OkResponse.self
        )
    }

    private struct OAuthStartBody: Encodable {
        let client: String
        let deviceName: String?
        enum CodingKeys: String, CodingKey {
            case client
            case deviceName = "device_name"
        }
    }

    func startOAuth(provider: String, client: String = "ios", deviceName: String?) async throws -> OAuthStartResponse {
        return try await postJSON(
            "/auth/oauth/\(provider)/start",
            body: OAuthStartBody(client: client, deviceName: deviceName),
            as: OAuthStartResponse.self
        )
    }

    /// Authenticated in-session Google link (returns the provider authorize URL).
    func startExternalIdentityOAuthLink(
        provider: String,
        client: String = "ios",
        deviceName: String?
    ) async throws -> OAuthStartResponse {
        return try await postJSON(
            "/users/me/external-identities/\(provider)/oauth-start",
            body: OAuthStartBody(client: client, deviceName: deviceName),
            as: OAuthStartResponse.self
        )
    }

    func exchangeOAuthHandoff(
        code: String,
        client: String = "ios",
        trustedDevice: String? = nil
    ) async throws -> LoginResponse {
        struct Body: Encodable {
            let code: String
            let client: String
            let trustedDevice: String?
            enum CodingKeys: String, CodingKey {
                case code, client
                case trustedDevice = "trusted_device"
            }
        }
        return try await postJSON(
            "/auth/oauth/handoff",
            body: Body(code: code, client: client, trustedDevice: trustedDevice),
            as: LoginResponse.self
        )
    }

    func listFriends() async throws -> [FriendDto] {
        try await getJSON("/friends", as: [FriendDto].self)
    }

    func sendFriendRequest(friendId: String) async throws -> FriendActionResultDto {
        try await postJSON(
            "/friends",
            body: ["friend_id": friendId],
            as: FriendActionResultDto.self
        )
    }

    func removeFriend(friendId: String) async throws {
        let request = try makeRequest(
            "DELETE",
            "/friends",
            query: [URLQueryItem(name: "friend_id", value: friendId)]
        )
        _ = try await send(request)
    }

    func cancelFriendRequest(friendshipId: String) async throws {
        let request = try makeRequest(
            "DELETE",
            "/friends/requests/\(friendshipId)"
        )
        _ = try await send(request)
    }

    func listFriendRequests(direction: String) async throws -> [FriendRequestDto] {
        try await getJSON(
            "/friends/requests",
            query: [URLQueryItem(name: "direction", value: direction)],
            as: [FriendRequestDto].self
        )
    }

    func acceptFriendRequest(userId: String) async throws -> FriendActionResultDto {
        try await postJSON(
            "/friends/requests/\(userId)/accept",
            body: EmptyRequest(),
            as: FriendActionResultDto.self
        )
    }

    func searchUsers(query: String) async throws -> [UserSearchResultDto] {
        try await getJSON(
            "/friends/search",
            query: [URLQueryItem(name: "q", value: query)],
            as: [UserSearchResultDto].self
        )
    }

    func requestRegisterCode(email: String, inviteToken: String?) async throws {
        try await postEmptyJSON(
            "/auth/register/request-code",
            body: RegisterCodeRequest(email: email, inviteToken: inviteToken)
        )
    }

    func register(_ request: RegisterRequest) async throws -> LoginResponse {
        try await postJSON("/auth/register", body: request, as: LoginResponse.self)
    }

    func refresh(refreshToken: String) async throws -> LoginResponse {
        try await postJSON("/auth/refresh", body: RefreshRequest(refreshToken: refreshToken), as: LoginResponse.self)
    }

    func appleChallenge() async throws -> AppleChallenge {
        try await postJSON("/auth/apple/challenge", body: EmptyRequest(), as: AppleChallenge.self)
    }

    func appleLogin(_ payload: AppleAuthorizationPayload) async throws -> LoginResponse {
        try await postJSON("/auth/apple", body: payload, as: LoginResponse.self)
    }

    func linkApple(_ payload: AppleAuthorizationPayload) async throws {
        _ = try await postJSON("/users/me/external-identities/apple", body: payload, as: JSONValue.self)
    }

    func appleIdentityStatus() async throws -> AppleIdentityStatus {
        try await getJSON("/users/me/external-identities/apple", as: AppleIdentityStatus.self)
    }

    func externalIdentityStatus(provider: String) async throws -> ExternalIdentityStatusDto {
        try await getJSON("/users/me/external-identities/\(provider)", as: ExternalIdentityStatusDto.self)
    }

    func unlinkExternalIdentity(provider: String) async throws {
        try await deleteEmpty("/users/me/external-identities/\(provider)")
    }

    func deleteAccount(currentPassword: String?, apple: AppleAuthorizationPayload?) async throws {
        try await postEmptyJSON(
            "/users/me/delete",
            body: DeleteAccountRequest(confirmation: "DELETE", currentPassword: currentPassword, apple: apple)
        )
        if let accountId { try await submissionOutbox?.eraseAccount(server: baseURL.absoluteString, account: accountId) }
    }

    func setPassword(_ password: String, apple: AppleAuthorizationPayload) async throws -> LoginResponse {
        try await postJSON(
            "/users/me/password",
            body: SetPasswordRequest(newPassword: password, apple: apple),
            as: LoginResponse.self
        )
    }

    func report(targetType: String, targetId: String, channelId: String?, reason: String, details: String?) async throws {
        try await postEmptyJSON(
            "/reports",
            body: CreateReportRequest(targetType: targetType, targetId: targetId, channelId: channelId, reason: reason, details: details)
        )
    }

    func blockUser(_ userId: String) async throws {
        _ = try await postJSON("/friends/block", body: ["user_id": userId], as: JSONValue.self)
    }

    func unblockUser(_ userId: String) async throws {
        _ = try await postJSON("/friends/unblock", body: ["user_id": userId], as: JSONValue.self)
    }

    func blockedUsers() async throws -> [BlockedUserDto] {
        try await getJSON("/friends/blocks", as: [BlockedUserDto].self)
    }

    func storedAIConsents() async throws -> [StoredAIConsent] {
        try await getJSON("/users/me/ai-consents", as: [StoredAIConsent].self)
    }

    func getMe() async throws -> MeProfileDto {
        try await getJSON("/users/me", as: MeProfileDto.self)
    }

    func updateMe(
        displayName: String?,
        bio: String?,
        statusText: String?,
        statusEmoji: String?
    ) async throws -> MeProfileDto {
        struct Body: Encodable {
            let displayName: String?
            let bio: String?
            let statusText: String?
            let statusEmoji: String?
            enum CodingKeys: String, CodingKey {
                case displayName = "display_name"
                case bio
                case statusText = "status_text"
                case statusEmoji = "status_emoji"
            }
        }
        return try await patchJSON(
            "/users/me",
            body: Body(
                displayName: displayName,
                bio: bio,
                statusText: statusText,
                statusEmoji: statusEmoji
            ),
            as: MeProfileDto.self
        )
    }

    func uploadUserAvatar(data: Data, contentType: String) async throws -> String {
        try await uploadAvatar(path: "/users/me/avatar", data: data, contentType: contentType)
    }

    func uploadBotAvatar(botId: String, data: Data, contentType: String) async throws -> String {
        try await uploadAvatar(path: "/bots/\(botId)/avatar", data: data, contentType: contentType)
    }

    func uploadChannelAvatar(channelId: String, data: Data, contentType: String) async throws -> String {
        try await uploadAvatar(path: "/channels/\(channelId)/avatar", data: data, contentType: contentType)
    }

    func uploadWorkspaceAvatar(workspaceId: String, data: Data, contentType: String) async throws -> String {
        try await uploadAvatar(path: "/workspaces/\(workspaceId)/avatar", data: data, contentType: contentType)
    }

    private func uploadAvatar(path: String, data: Data, contentType: String) async throws -> String {
        struct Resp: Decodable {
            let avatarURL: String
            enum CodingKeys: String, CodingKey { case avatarURL = "avatar_url" }
        }
        var request = try makeRequest("POST", path, body: data)
        request.setValue(contentType, forHTTPHeaderField: "Content-Type")
        return try decode(Resp.self, from: try await send(request)).avatarURL
    }

    func grantAIConsent(channelId: String, disclosure: AIDataDisclosure) async throws {
        _ = try await postJSON(
            "/channels/\(channelId)/bots/\(disclosure.botId)/ai-consent",
            body: ["policy_version": disclosure.policyVersion],
            as: JSONValue.self
        )
    }

    func revokeAIConsent(channelId: String, botId: String) async throws {
        try await deleteEmpty("/channels/\(channelId)/bots/\(botId)/ai-consent")
    }

    func logout() async throws {
        try await postEmpty("/auth/logout")
    }

    func changePassword(
        currentPassword: String? = nil,
        newPassword: String,
        twoFactorCode: String? = nil
    ) async throws -> LoginResponse {
        try await postJSON(
            "/auth/change-password",
            body: ChangePasswordRequest(
                currentPassword: currentPassword,
                newPassword: newPassword,
                twoFactorCode: twoFactorCode
            ),
            as: LoginResponse.self
        )
    }

    func verifyTwoFactorLogin(
        transactionId: String,
        code: String,
        method: String = "code",
        rememberDevice: Bool = true
    ) async throws -> LoginResponse {
        try await postJSON(
            "/auth/2fa/login",
            body: TwoFactorLoginRequest(
                transactionId: transactionId,
                code: code,
                method: method,
                rememberDevice: rememberDevice
            ),
            as: LoginResponse.self
        )
    }

    func sendTwoFactorEmail(transactionId: String) async throws -> TwoFactorEmailSendResponse {
        try await postJSON(
            "/auth/2fa/email/send",
            body: TwoFactorEmailSendRequest(transactionId: transactionId),
            as: TwoFactorEmailSendResponse.self
        )
    }

    func twoFactorStatus() async throws -> TwoFactorStatusResponse {
        try await getJSON("/auth/2fa/status", as: TwoFactorStatusResponse.self)
    }

    func setupTwoFactor() async throws -> TwoFactorSetupResponse {
        try await postJSON("/auth/2fa/setup", body: EmptyRequest(), as: TwoFactorSetupResponse.self)
    }

    func enableTwoFactor(code: String) async throws -> TwoFactorEnableResponse {
        try await postJSON("/auth/2fa/enable", body: TwoFactorCodeRequest(code: code), as: TwoFactorEnableResponse.self)
    }

    func disableTwoFactor(code: String) async throws {
        _ = try await postJSON("/auth/2fa/disable", body: TwoFactorCodeRequest(code: code), as: OkFlagResponse.self)
    }

    func setEmailTwoFactor(enabled: Bool) async throws -> TwoFactorMethodResponse {
        try await postJSON(
            "/auth/2fa/methods/email",
            body: TwoFactorEmailMethodRequest(enabled: enabled),
            as: TwoFactorMethodResponse.self
        )
    }

    func setPasswordTwoFactor(enabled: Bool) async throws -> TwoFactorMethodResponse {
        try await postJSON(
            "/auth/2fa/methods/password",
            body: TwoFactorEmailMethodRequest(enabled: enabled),
            as: TwoFactorMethodResponse.self
        )
    }

    func listTrustedDevices() async throws -> [TrustedDeviceDto] {
        try await getJSON("/auth/trusted-devices", as: [TrustedDeviceDto].self)
    }

    func revokeTrustedDevice(trustedDeviceId: String) async throws {
        try await deleteEmpty("/auth/trusted-devices/\(trustedDeviceId)")
    }

    func regenerateRecoveryCodes() async throws -> TwoFactorEnableResponse {
        try await postJSON("/auth/2fa/recovery-codes", body: EmptyRequest(), as: TwoFactorEnableResponse.self)
    }

    func setInitialPassword(_ password: String) async throws -> LoginResponse {
        struct Body: Encodable {
            let newPassword: String
            enum CodingKeys: String, CodingKey { case newPassword = "new_password" }
        }
        return try await postJSON("/auth/set-password", body: Body(newPassword: password), as: LoginResponse.self)
    }

    func startIdentityConfirmation() async throws -> IdentityConfirmationFlow {
        struct Body: Encodable {
            let purpose = "step_up"
            let client = "ios"
        }
        return try await postJSON("/auth/flows/start", body: Body(), as: IdentityConfirmationFlow.self)
    }

    func confirmIdentity(transactionId: String, method: String, value: String) async throws -> IdentityConfirmationFlow {
        let suffix = method == "password" ? "password" : method == "email" ? "email/verify" : "totp/verify"
        let body = [method == "password" ? "password" : "code": value]
        return try await postJSON("/auth/flows/\(transactionId)/\(suffix)", body: body, as: IdentityConfirmationFlow.self)
    }

    func sendIdentityConfirmationEmail(transactionId: String) async throws {
        try await postEmpty("/auth/flows/\(transactionId)/email/send")
    }

    func identityConfirmationPasskeyOptions(transactionId: String) async throws -> PasskeyAssertOptionsResponse {
        try await postJSON("/auth/flows/\(transactionId)/passkey/options", body: EmptyRequest(), as: PasskeyAssertOptionsResponse.self)
    }

    func confirmIdentityPasskey(transactionId: String, credential: [String: Any]) async throws -> IdentityConfirmationFlow {
        try await postRawJSON("/auth/flows/\(transactionId)/passkey/verify", object: ["credential": credential], as: IdentityConfirmationFlow.self)
    }

    func cancelIdentityConfirmation(transactionId: String) async throws {
        try await postEmpty("/auth/flows/\(transactionId)/cancel")
    }

    // MARK: Passkeys

    func passkeyRegisterOptions(name: String? = nil) async throws -> PasskeyRegisterOptionsResponse {
        struct Body: Encodable {
            let name: String?
        }
        return try await postJSON(
            "/auth/passkey/register/options",
            body: Body(name: name),
            as: PasskeyRegisterOptionsResponse.self
        )
    }

    func passkeyRegisterFinish(transactionId: String, credential: [String: Any]) async throws -> PasskeyRegisterFinishResponse {
        let body: [String: Any] = [
            "transaction_id": transactionId,
            "credential": credential,
        ]
        return try await postRawJSON("/auth/passkey/register/finish", object: body, as: PasskeyRegisterFinishResponse.self)
    }

    func listPasskeys() async throws -> [PasskeyCredentialDto] {
        try await getJSON("/auth/passkey/credentials", as: [PasskeyCredentialDto].self)
    }

    func deletePasskey(credentialPk: String) async throws {
        try await deleteEmpty("/auth/passkey/credentials/\(credentialPk)")
    }

    func passkeyFactorOptions(transactionId: String) async throws -> PasskeyAssertOptionsResponse {
        struct Body: Encodable {
            let transactionId: String
            enum CodingKeys: String, CodingKey { case transactionId = "transaction_id" }
        }
        return try await postJSON(
            "/auth/2fa/passkey/options",
            body: Body(transactionId: transactionId),
            as: PasskeyAssertOptionsResponse.self
        )
    }

    func passkeyFactorVerify(
        transactionId: String,
        credential: [String: Any],
        rememberDevice: Bool = true
    ) async throws -> LoginResponse {
        let body: [String: Any] = [
            "transaction_id": transactionId,
            "credential": credential,
            "remember_device": rememberDevice,
        ]
        return try await postRawJSON("/auth/2fa/passkey/verify", object: body, as: LoginResponse.self)
    }

    // MARK: Step-up (server/src/api/auth_flow.rs)

    func startStepUpFlow(actionClass: String = "sensitive_action") async throws -> AuthFlowResponse {
        struct Body: Encodable {
            let purpose = "step_up"
            let client = "ios"
            let actionClass: String
            enum CodingKeys: String, CodingKey {
                case purpose, client
                case actionClass = "action_class"
            }
        }
        return try await postJSON("/auth/flows/start", body: Body(actionClass: actionClass), as: AuthFlowResponse.self)
    }

    func verifyStepUpPassword(transactionId: String, password: String) async throws -> AuthFlowResponse {
        try await postJSON(
            "/auth/flows/\(transactionId)/password",
            body: ["password": password],
            as: AuthFlowResponse.self
        )
    }

    /// `method` is `email`, `totp`, or `recovery_code`; the TOTP endpoint also
    /// accepts recovery codes.
    func verifyStepUpCode(transactionId: String, method: String, code: String) async throws -> AuthFlowResponse {
        let suffix = method == "email" ? "email/verify" : "totp/verify"
        return try await postJSON(
            "/auth/flows/\(transactionId)/\(suffix)",
            body: ["code": code],
            as: AuthFlowResponse.self
        )
    }

    func sendStepUpEmail(transactionId: String) async throws {
        try await postEmpty("/auth/flows/\(transactionId)/email/send")
    }

    func stepUpPasskeyOptions(transactionId: String) async throws -> PasskeyAssertOptionsResponse {
        try await postJSON(
            "/auth/flows/\(transactionId)/passkey/options",
            body: EmptyRequest(),
            as: PasskeyAssertOptionsResponse.self
        )
    }

    func verifyStepUpPasskey(transactionId: String, credential: [String: Any]) async throws -> AuthFlowResponse {
        try await postRawJSON(
            "/auth/flows/\(transactionId)/passkey/verify",
            object: ["credential": credential],
            as: AuthFlowResponse.self
        )
    }

    func cancelStepUpFlow(transactionId: String) async throws {
        try await postEmpty("/auth/flows/\(transactionId)/cancel")
    }

    private func postRawJSON<T: Decodable>(_ path: String, object: [String: Any], as type: T.Type) async throws -> T {
        let data = try JSONSerialization.data(withJSONObject: object)
        let request = try makeRequest("POST", path, body: data)
        return try decode(type, from: try await send(request))
    }

    // MARK: Workspaces / channels

    func listWorkspaces() async throws -> [WorkspaceDto] {
        try await getJSON("/workspaces", as: [WorkspaceDto].self)
    }

    func createWorkspace(name: String) async throws -> WorkspaceDto {
        try await postJSON("/workspaces", body: CreateWorkspaceRequest(name: name), as: WorkspaceDto.self)
    }

    func personalWorkspace() async throws -> WorkspaceDto {
        try await getJSON("/workspaces/personal", as: WorkspaceDto.self)
    }

    func updateWorkspace(workspaceId: String, name: String) async throws -> WorkspaceDto {
        struct Body: Encodable { let name: String }
        return try await patchJSON(
            "/workspaces/\(workspaceId)", body: Body(name: name), as: WorkspaceDto.self
        )
    }

    func deleteWorkspace(workspaceId: String) async throws {
        try await deleteEmpty("/workspaces/\(workspaceId)")
    }

    func leaveWorkspace(workspaceId: String) async throws {
        try await postEmpty("/workspaces/\(workspaceId)/leave")
    }

    func listWorkspaceMembers(workspaceId: String) async throws -> [WorkspaceMemberDto] {
        try await getJSON("/workspaces/\(workspaceId)/members", as: [WorkspaceMemberDto].self)
    }

    func inviteWorkspaceMember(workspaceId: String, identifier: String, role: String) async throws {
        struct Body: Encodable { let identifier: String; let role: String }
        _ = try await postJSON(
            "/workspaces/\(workspaceId)/invite",
            body: Body(identifier: identifier, role: role),
            as: JSONValue.self
        )
    }

    func addWorkspaceMember(
        workspaceId: String,
        memberId: String,
        memberType: String,
        role: String
    ) async throws {
        struct Body: Encodable {
            let memberId: String
            let memberType: String
            let role: String

            enum CodingKeys: String, CodingKey {
                case memberId = "member_id"
                case memberType = "member_type"
                case role
            }
        }
        _ = try await postJSON(
            "/workspaces/\(workspaceId)/members",
            body: Body(memberId: memberId, memberType: memberType, role: role),
            as: JSONValue.self
        )
    }

    func setWorkspaceMemberRole(workspaceId: String, userId: String, role: String) async throws {
        struct Body: Encodable { let role: String }
        _ = try await patchJSON(
            "/workspaces/\(workspaceId)/members/\(userId)",
            body: Body(role: role),
            as: JSONValue.self
        )
    }

    func removeWorkspaceMember(workspaceId: String, userId: String) async throws {
        try await deleteEmpty("/workspaces/\(workspaceId)/members/\(userId)")
    }

    func listAuthSessions() async throws -> [AuthSessionSummary] {
        try await getJSON("/auth/sessions", as: [AuthSessionSummary].self)
    }

    func revokeAuthSession(sessionId: String) async throws {
        try await deleteEmpty("/auth/sessions/\(sessionId)")
    }

    func listChannels(workspaceId: String?) async throws -> [ChannelDto] {
        var query: [URLQueryItem] = []
        if let workspaceId {
            query.append(URLQueryItem(name: "workspace_id", value: workspaceId))
        }
        return try await getJSON("/channels", query: query, as: [ChannelDto].self)
    }

    /// Newest message per channel, for conversation-list previews. Channels with
    /// no visible message (or that the caller hasn't joined) are absent.
    func latestMessages(channelIds: [String]) async throws -> [MessageDto] {
        try await postJSON(
            "/channels/latest-messages",
            body: LatestMessagesRequest(channelIds: channelIds),
            as: LatestMessagesResponse.self
        ).messages
    }

    func listDMs() async throws -> [ChannelDto] {
        try await getJSON("/channels/dm", as: [ChannelDto].self)
    }

    func listMembers(channelId: String) async throws -> [ChannelMemberDto] {
        try await getJSON("/channels/\(channelId)/members", as: [ChannelMemberDto].self)
    }

    // MARK: Membership management (channel admin only)

    /// Typeahead for both "invite a person" and "add a bot" — one endpoint, the
    /// `member_type` on each result tells them apart. Requires q.count >= 2.
    func searchInvitable(channelId: String, query: String) async throws -> [InvitableItem] {
        try await getJSON(
            "/channels/\(channelId)/invitable",
            query: [URLQueryItem(name: "q", value: query)],
            as: InvitableResponse.self
        ).results
    }

    /// Adding a BOT binds it immediately; adding a USER only creates a pending
    /// invite they must accept. The response's `status` says which happened.
    @discardableResult
    func addMember(channelId: String, memberId: String, memberType: String, role: String? = nil) async throws -> AddMemberResponse {
        try await postJSON(
            "/channels/\(channelId)/members",
            body: AddMemberRequest(memberId: memberId, memberType: memberType, role: role),
            as: AddMemberResponse.self
        )
    }

    func removeMember(channelId: String, memberId: String) async throws {
        try await deleteEmpty("/channels/\(channelId)/members/\(memberId)")
    }

    func setMemberRole(channelId: String, memberId: String, role: String) async throws {
        _ = try await patchJSON(
            "/channels/\(channelId)/members/\(memberId)",
            body: MemberRoleRequest(role: role),
            as: JSONValue.self
        )
    }

    // MARK: Channel settings

    func updateChannel(channelId: String, _ update: ChannelUpdateRequest) async throws -> ChannelDto {
        try await patchJSON("/channels/\(channelId)", body: update, as: ChannelDto.self)
    }

    func getChannel(channelId: String) async throws -> ChannelDto {
        try await getJSON("/channels/\(channelId)", as: ChannelDto.self)
    }

    func deleteChannel(channelId: String) async throws {
        try await deleteEmpty("/channels/\(channelId)")
    }

    func leaveChannel(channelId: String) async throws {
        try await postEmpty("/channels/\(channelId)/leave")
    }

    func setChannelMuted(channelId: String, muted: Bool) async throws {
        struct Body: Encodable { let muted: Bool }
        _ = try await putJSON("/channels/\(channelId)/notification-preference", body: Body(muted: muted), as: JSONValue.self)
    }

    func listMutedChannelIds() async throws -> Set<String> {
        struct Response: Decodable {
            let channelIds: [String]
            enum CodingKeys: String, CodingKey { case channelIds = "channel_ids" }
        }
        return Set(try await getJSON("/channels/notification-preferences", as: Response.self).channelIds)
    }

    // MARK: Invite links (WORKSPACE-scoped, workspace-admin gated)

    /// Returns every link in the workspace — there is no server-side channel
    /// filter, so callers narrow by `channelId` themselves.
    func listInviteLinks(workspaceId: String) async throws -> [InviteLinkDto] {
        try await getJSON("/workspaces/\(workspaceId)/invite-links", as: [InviteLinkDto].self)
    }

    func createInviteLink(workspaceId: String, channelId: String?, expiresInHours: Int?, maxUses: Int?) async throws -> InviteLinkDto {
        try await postJSON(
            "/workspaces/\(workspaceId)/invite-links",
            body: CreateInviteLinkRequest(expiresInHours: expiresInHours, maxUses: maxUses, channelId: channelId),
            as: InviteLinkDto.self
        )
    }

    func revokeInviteLink(workspaceId: String, linkId: String) async throws {
        try await deleteEmpty("/workspaces/\(workspaceId)/invite-links/\(linkId)")
    }

    func markRead(channelId: String) async throws {
        try await postEmpty("/channels/\(channelId)/read")
    }

    // MARK: Messages

    func listMessages(
        channelId: String,
        before: String? = nil,
        after: String? = nil,
        sinceSeq: Int64? = nil,
        limit: Int = 50
    ) async throws -> ListMessagesResponse {
        var query = [URLQueryItem(name: "limit", value: String(limit))]
        if let before {
            query.append(URLQueryItem(name: "before", value: before))
        }
        if let after {
            query.append(URLQueryItem(name: "after", value: after))
        }
        if let sinceSeq {
            query.append(URLQueryItem(name: "since_seq", value: String(sinceSeq)))
        }
        return try await getJSON("/channels/\(channelId)/messages", query: query, as: ListMessagesResponse.self)
    }

    func searchMessages(
        channelId: String,
        query searchQuery: String,
        before: String? = nil,
        limit: Int = 50
    ) async throws -> ListMessagesResponse {
        var query = [
            URLQueryItem(name: "query", value: searchQuery),
            URLQueryItem(name: "limit", value: String(limit)),
        ]
        if let before {
            query.append(URLQueryItem(name: "before", value: before))
        }
        return try await getJSON("/channels/\(channelId)/messages", query: query, as: ListMessagesResponse.self)
    }

    func sendMessage(channelId: String, _ body: SendMessageRequest) async throws -> MessageDto {
        guard let submissionOutbox else { throw APIError.unauthorized }
        let scope = try submissionScope(channelId)
        do {
            let receipt = try await submissionOutbox.send(scope, request: body.submissionRequest(), draftText: body.localDraftText ?? body.content,
                                                          using: self, recoveringUncertain: { Self.isUncertainSubmission($0) })
            return try await resolveSubmissionMessage(scope, receipt: receipt)
        } catch { throw Self.consentError(error) }
    }

    func listDiscussions(
        channelId: String,
        cursor: String? = nil,
        query searchQuery: String? = nil,
        limit: Int = 30
    ) async throws -> ListDiscussionsResponseDto {
        var query = [URLQueryItem(name: "limit", value: String(limit))]
        if let cursor { query.append(URLQueryItem(name: "cursor", value: cursor)) }
        if let searchQuery, !searchQuery.isEmpty {
            query.append(URLQueryItem(name: "q", value: searchQuery))
        }
        return try await getJSON(
            "/channels/\(channelId)/discussions",
            query: query,
            as: ListDiscussionsResponseDto.self
        )
    }

    func discussion(
        channelId: String,
        rootMessageId: String,
        before: String? = nil,
        limit: Int = 50
    ) async throws -> DiscussionDetailResponseDto {
        var query = [URLQueryItem(name: "limit", value: String(limit))]
        if let before { query.append(URLQueryItem(name: "before", value: before)) }
        return try await getJSON(
            "/channels/\(channelId)/discussions/\(rootMessageId)",
            query: query,
            as: DiscussionDetailResponseDto.self
        )
    }

    // MARK: Voice

    func joinVoice(channelId: String) async throws -> VoiceJoinResponse {
        try await postJSON("/channels/\(channelId)/voice/join", body: [String: String](), as: VoiceJoinResponse.self)
    }

    func voiceState(channelId: String) async throws -> VoiceStateResponse {
        try await getJSON("/channels/\(channelId)/voice/state", as: VoiceStateResponse.self)
    }

    func dictationCapability(channelId: String) async throws -> DictationCapabilityResponse {
        try await getJSON("/channels/\(channelId)/voice/dictation-capability", as: DictationCapabilityResponse.self)
    }

    /// Short-lived 16 kHz mono PCM captured for Composer dictation. The Gateway
    /// owns the provider credential and returns text only; audio is never saved
    /// as a message, attachment, or channel transcript.
    func dictate(channelId: String, pcm16: Data) async throws -> String {
        var request = try makeRequest("POST", "/channels/\(channelId)/voice/dictation", body: pcm16)
        request.setValue("audio/pcm;rate=16000;channels=1", forHTTPHeaderField: "Content-Type")
        let response: DictationTranscriptResponse = try decode(DictationTranscriptResponse.self, from: try await send(request))
        return response.transcript
    }

    func voiceTranscript(channelId: String, afterSeq: Int64 = 0) async throws -> [VoiceTranscriptSegment] {
        try await getJSON("/channels/\(channelId)/voice/transcript", query: [
            URLQueryItem(name: "after_seq", value: String(afterSeq)),
            URLQueryItem(name: "limit", value: "100"),
        ], as: [VoiceTranscriptSegment].self)
    }

    func grantVoiceConsent(channelId: String) async throws -> VoiceConsentResponse {
        try await postJSON("/channels/\(channelId)/voice/consent", body: [String: String](), as: VoiceConsentResponse.self)
    }

    func setVoiceTranscription(channelId: String, enabled: Bool) async throws -> VoiceTranscriptionControlResponse {
        try await postJSON(
            "/channels/\(channelId)/voice/transcription/\(enabled ? "start" : "stop")",
            body: [String: String](),
            as: VoiceTranscriptionControlResponse.self
        )
    }

    func resolveTaskClaim(channelId: String, claimId: String, decision: String) async throws -> TaskClaimUpdate {
        try await postJSON(
            "/channels/\(channelId)/task-claims/\(claimId)/resolve",
            body: ["decision": decision],
            as: TaskClaimUpdate.self
        )
    }

    func listTaskClaims(channelId: String, status: String? = nil) async throws -> [TaskClaimDto] {
        var query: [URLQueryItem] = []
        if let status { query.append(URLQueryItem(name: "status", value: status)) }
        return try await getJSON(
            "/channels/\(channelId)/task-claims", query: query,
            as: TaskClaimsResponse.self
        ).claims
    }

    func cancelTaskClaim(channelId: String, claimId: String) async throws -> TaskClaimUpdate {
        try await postJSON(
            "/channels/\(channelId)/task-claims/\(claimId)/cancel",
            body: [String: String](), as: TaskClaimUpdate.self
        )
    }

    func botMonitoring(channelId: String, botId: String) async throws -> BotMonitoringDto {
        try await getJSON(
            "/channels/\(channelId)/bots/\(botId)/monitoring",
            as: BotMonitoringDto.self
        )
    }

    func updateBotMonitoring(
        channelId: String, botId: String, update: BotMonitoringUpdate
    ) async throws -> BotMonitoringDto {
        try await putJSON(
            "/channels/\(channelId)/bots/\(botId)/monitoring", body: update,
            as: BotMonitoringDto.self
        )
    }

    func cancelMessage(channelId: String, msgId: String) async throws {
        _ = try await postJSON(
            "/channels/\(channelId)/messages/\(msgId)/cancel",
            body: [String: String](), as: JSONValue.self
        )
    }

    // MARK: Files

    /// Raw file bytes (Bearer-authed). `download` serves the original; otherwise
    /// the inline preview (a PDF rendition for office docs).
    func fileData(fileId: String, download: Bool = true) async throws -> Data {
        let request = try makeRequest("GET", "/files/\(fileId)/\(download ? "download" : "preview")")
        return try await send(request)
    }

    func uploadFile(
        channelId: String, filename: String, contentType: String, data: Data
    ) async throws -> MessageFileRef {
        var request = try makeRequest("POST", "/files", query: [
            URLQueryItem(name: "channel_id", value: channelId),
            URLQueryItem(name: "filename", value: filename),
            URLQueryItem(name: "content_type", value: contentType),
        ], body: data)
        request.setValue(contentType, forHTTPHeaderField: "Content-Type")
        return try decode(MessageFileRef.self, from: try await send(request))
    }

    func listWorkbenchTemplates() async throws -> [WorkbenchTemplateRow] {
        let extensions = try await getJSON(
            "/workbench/extensions", as: [WorkbenchExtensionSummary].self)
        var scenes: [WorkbenchTemplateRow] = []
        for extensionValue in extensions {
            for contribution in extensionValue.scenes {
                let scene = try await getJSON(
                    "/workbench/extensions/\(extensionValue.id)/scenes/\(contribution.id)",
                    as: WorkbenchResolvedScene.self)
                let runtimeId = "extension:\(extensionValue.id):\(contribution.id)"
                // The DTO normalizes both the published v1 file/renderer response and
                // the current source/view response before this boundary.
                let manifest = WorkbenchTemplateManifest(
                    id: runtimeId,
                    title: scene.title,
                    items: scene.items,
                    seed: Dictionary(uniqueKeysWithValues: scene.seed.map {
                        ($0.path, JSONValue.string($0.content))
                    }),
                    pin: scene.pin)
                scenes.append(WorkbenchTemplateRow(
                    tplId: runtimeId, title: scene.title, manifest: manifest,
                    origin: extensionValue.origin))
            }
        }
        return scenes
    }

    // MARK: Remote workspace

    /// `bot_id` + `path`, then any extra items, then the optional `root`.
    private func remoteWorkspaceQuery(
        botId: String, path: String, root: String?, extra: [URLQueryItem] = []
    ) -> [URLQueryItem] {
        var query = [URLQueryItem(name: "bot_id", value: botId), URLQueryItem(name: "path", value: path)] + extra
        if let root { query.append(URLQueryItem(name: "root", value: root)) }
        return query
    }

    func listRemoteWorkspaceBots(channelId: String) async throws -> [RemoteWorkspaceBot] {
        try await getJSON(
            "/channels/\(channelId)/workspace/bots", as: RemoteWorkspaceBotsResponse.self
        ).bots
    }

    func remoteWorkspaceTree(
        channelId: String, botId: String, path: String = "", root: String? = nil
    ) async throws -> RemoteWorkspaceTree {
        let query = remoteWorkspaceQuery(botId: botId, path: path, root: root)
        return try await getJSON(
            "/channels/\(channelId)/workspace/tree", query: query, as: RemoteWorkspaceTree.self
        )
    }

    func remoteWorkspaceFile(
        channelId: String, botId: String, path: String, root: String? = nil
    ) async throws -> RemoteWorkspaceFile {
        let query = remoteWorkspaceQuery(botId: botId, path: path, root: root)
        return try await getJSON(
            "/channels/\(channelId)/workspace/file", query: query, as: RemoteWorkspaceFile.self
        )
    }

    func writeRemoteWorkspaceFile(
        channelId: String, botId: String, path: String, root: String?,
        content: String, ifMatch: String?
    ) async throws -> RemoteWorkspaceWriteResult {
        let query = remoteWorkspaceQuery(botId: botId, path: path, root: root)
        var request = try makeRequest(
            "PUT", "/channels/\(channelId)/workspace/file", query: query,
            body: Data(content.utf8)
        )
        request.setValue("text/plain; charset=utf-8", forHTTPHeaderField: "Content-Type")
        if let ifMatch { request.setValue(ifMatch, forHTTPHeaderField: "If-Match") }
        return try decode(RemoteWorkspaceWriteResult.self, from: try await send(request))
    }

    func remoteGitStatus(
        channelId: String, botId: String, path: String = "", root: String? = nil
    ) async throws -> RemoteGitStatus {
        let query = remoteWorkspaceQuery(botId: botId, path: path, root: root)
        return try await getJSON(
            "/channels/\(channelId)/workspace/git/status", query: query, as: RemoteGitStatus.self
        )
    }

    func remoteGitDiff(
        channelId: String, botId: String, path: String = "", staged: Bool = false,
        root: String? = nil
    ) async throws -> RemoteGitDiff {
        let query = remoteWorkspaceQuery(
            botId: botId, path: path, root: root,
            extra: staged ? [URLQueryItem(name: "staged", value: "true")] : []
        )
        return try await getJSON(
            "/channels/\(channelId)/workspace/git/diff", query: query, as: RemoteGitDiff.self
        )
    }

    func remoteGitLog(
        channelId: String, botId: String, root: String? = nil,
        limit: Int = 50, skip: Int = 0
    ) async throws -> RemoteGitLog {
        var query = [
            URLQueryItem(name: "bot_id", value: botId),
            URLQueryItem(name: "limit", value: String(limit)),
            URLQueryItem(name: "skip", value: String(skip)),
        ]
        if let root { query.append(URLQueryItem(name: "root", value: root)) }
        return try await getJSON(
            "/channels/\(channelId)/workspace/git/log", query: query, as: RemoteGitLog.self
        )
    }

    func remoteGitCommitFiles(
        channelId: String, botId: String, commit: String, root: String? = nil
    ) async throws -> RemoteGitCommitFiles {
        var query = [
            URLQueryItem(name: "bot_id", value: botId),
            URLQueryItem(name: "commit", value: commit),
        ]
        if let root { query.append(URLQueryItem(name: "root", value: root)) }
        return try await getJSON(
            "/channels/\(channelId)/workspace/git/commit-files", query: query,
            as: RemoteGitCommitFiles.self
        )
    }

    func remoteGitShow(
        channelId: String, botId: String, commit: String, path: String? = nil,
        root: String? = nil
    ) async throws -> RemoteGitShow {
        var query = [
            URLQueryItem(name: "bot_id", value: botId),
            URLQueryItem(name: "commit", value: commit),
        ]
        if let path { query.append(URLQueryItem(name: "path", value: path)) }
        if let root { query.append(URLQueryItem(name: "root", value: root)) }
        return try await getJSON(
            "/channels/\(channelId)/workspace/git/show", query: query, as: RemoteGitShow.self
        )
    }

    // MARK: Approvals (ACP permission resolution)

    /// Resolve a pending permission request by option id (allow/reject).
    /// `delivered=false` means the decision was recorded but the agent's
    /// connector/session was offline to receive it.
    func resolvePermission(
        channelId: String,
        requestId: String,
        optionId: String
    ) async throws -> ResolveResponse {
        let encoded = requestId.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? requestId
        return try await postJSON(
            "/channels/\(channelId)/permissions/\(encoded)/resolve",
            body: ResolvePermissionRequest(optionId: optionId),
            as: ResolveResponse.self
        )
    }

    /// Acknowledge an ACP agent re-auth card (`retry` / `cancel`).
    func ackAuthRequired(
        channelId: String,
        requestId: String,
        action: String
    ) async throws -> AuthAckResponse {
        let encoded = requestId.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? requestId
        return try await postJSON(
            "/channels/\(channelId)/auth-required/\(encoded)/ack",
            body: AuthAckRequest(action: action),
            as: AuthAckResponse.self
        )
    }

    // MARK: Scheduled messages

    func listScheduledMessages() async throws -> [ScheduledMessageDto] {
        try await getJSON("/scheduled-messages", as: ScheduledMessagesResponse.self).tasks
    }

    func createScheduledMessage(_ input: ScheduledMessageInput) async throws -> ScheduledMessageDto {
        try await postJSON("/scheduled-messages", body: input, as: ScheduledMessageDto.self)
    }

    func updateScheduledMessage(id: String, _ input: ScheduledMessageInput) async throws -> ScheduledMessageDto {
        try await putJSON("/scheduled-messages/\(id)", body: input, as: ScheduledMessageDto.self)
    }

    func deleteScheduledMessage(id: String) async throws {
        try await deleteEmpty("/scheduled-messages/\(id)")
    }

    func runScheduledMessageNow(id: String) async throws {
        try await postEmpty("/scheduled-messages/\(id)/run")
    }

    func listScheduledMessageRuns(id: String) async throws -> [ScheduledMessageRunDto] {
        try await getJSON("/scheduled-messages/\(id)/runs", as: ScheduledMessageRunsResponse.self).runs
    }

    // MARK: Email change

    func requestEmailUpdateCode(email: String) async throws {
        try await postEmptyJSON("/auth/email/request-code", body: ["email": email])
    }

    func updateEmail(email: String, code: String) async throws {
        try await postEmptyJSON("/auth/email/update", body: ["email": email, "code": code])
    }

    // MARK: Bot access (owner/admin)

    func listApprovers(botId: String) async throws -> [ApproverDto] {
        try await getJSON("/bots/\(botId)/approvers", as: ApproversResponse.self).delegates
    }

    func revokeApprover(botId: String, approver: ApproverDto) async throws {
        try await deleteEmpty("/bots/\(botId)/approvers/\(approver.userId)", query: [
            URLQueryItem(name: "channel_id", value: approver.channelId),
            URLQueryItem(name: "operation_kind", value: approver.operationKind ?? "*"),
        ])
    }

    func eventAccess(botId: String) async throws -> EventAccessDto {
        try await getJSON("/bots/\(botId)/event-access", as: EventAccessDto.self)
    }

    func upsertEventRule(botId: String, rule: EventRuleInput) async throws {
        _ = try await putJSON("/bots/\(botId)/event-access", body: rule, as: JSONValue.self)
    }

    func deleteEventRule(botId: String, rule: EventRuleDto) async throws {
        var query = [
            URLQueryItem(name: "subject_kind", value: rule.subjectKind),
            URLQueryItem(name: "subject_id", value: rule.subjectId),
            URLQueryItem(name: "event_class", value: rule.eventClass),
            URLQueryItem(name: "capability", value: rule.capability),
        ]
        if !rule.channelId.isEmpty {
            query.append(URLQueryItem(name: "channel_id", value: rule.channelId))
        }
        try await deleteEmpty("/bots/\(botId)/event-access", query: query)
    }

    func acpEvents(botId: String, limit: Int = 100) async throws -> [AcpEventDto] {
        try await getJSON(
            "/bots/\(botId)/acp-events",
            query: [URLQueryItem(name: "limit", value: String(limit))],
            as: AcpEventsResponse.self
        ).events
    }

    /// Answer an ACP form / URL elicitation. `content` only for an accepted form.
    func resolveElicitation(
        channelId: String,
        requestId: String,
        action: String,
        content: [String: JSONValue]? = nil
    ) async throws -> ResolveElicitationResponse {
        let encoded = requestId.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? requestId
        return try await postJSON(
            "/channels/\(channelId)/elicitations/\(encoded)/resolve",
            body: ResolveElicitationRequest(action: action, content: content),
            as: ResolveElicitationResponse.self
        )
    }

    /// Durable per-turn agent trace (incl. interleaved approvals). Used by the
    /// lazy "Agent steps" reveal — never fetch until the user expands.
    func fetchMessageTrace(
        channelId: String,
        msgId: String,
        limit: Int = 500
    ) async throws -> [TraceEventDto] {
        let encoded = msgId.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? msgId
        let response = try await getJSON(
            "/channels/\(channelId)/messages/\(encoded)/trace",
            query: [URLQueryItem(name: "limit", value: String(limit))],
            as: MessageTraceResponse.self
        )
        return response.events
    }
}

struct ResolvePermissionRequest: Encodable {
    let optionId: String
    enum CodingKeys: String, CodingKey { case optionId = "option_id" }
}

struct AuthAckRequest: Encodable {
    let action: String
}

extension APIClient {
    // MARK: Notifications / invites

    func listNotifications() async throws -> [NotificationDto] {
        try await getJSON("/notifications", as: [NotificationDto].self)
    }

    func acceptWorkspaceInvite(workspaceId: String) async throws {
        try await postEmpty("/workspaces/\(workspaceId)/accept")
    }

    func declineWorkspaceInvite(workspaceId: String) async throws {
        try await postEmpty("/workspaces/\(workspaceId)/decline")
    }

    func acceptChannelInvite(channelId: String) async throws {
        try await postEmpty("/channels/\(channelId)/accept")
    }

    func declineChannelInvite(channelId: String) async throws {
        try await postEmpty("/channels/\(channelId)/decline")
    }

    func acceptBotChannelInvite(channelId: String, botId: String) async throws {
        try await postEmpty("/channels/\(channelId)/bot-invites/\(botId)/accept")
    }

    func declineBotChannelInvite(channelId: String, botId: String) async throws {
        try await postEmpty("/channels/\(channelId)/bot-invites/\(botId)/decline")
    }

    // MARK: Agents

    func listBots() async throws -> [BotDto] {
        try await getJSON("/bots", as: [BotDto].self)
    }

    func listFleetHosts() async throws -> [FleetHostDto] {
        try await getJSON("/fleet/hosts", as: FleetHostListDto.self).hosts
    }

    func listOwnedHosts() async throws -> [OwnedHostDto] {
        try await getJSON("/me/hosts", as: OwnedHostListDto.self).hosts
    }

    func listHostSessions(botId: String, cursor: String? = nil) async throws -> HostSessionPageDto {
        let query = cursor.map { [URLQueryItem(name: "cursor", value: $0)] } ?? []
        return try await getJSON("/bots/\(botId)/sessions/discover", query: query, as: HostSessionPageDto.self)
    }

    func attachHostSession(channelId: String, botId: String, reference: String) async throws -> AttachHostSessionDto {
        struct Body: Encodable { let ref: String }
        return try await postJSON(
            "/channels/\(channelId)/bots/\(botId)/sessions/attach",
            body: Body(ref: reference), as: AttachHostSessionDto.self
        )
    }

    func setCodeExecutionTarget(channelId: String, botId: String, hostId: String) async throws {
        struct Target: Encodable {
            let botId: String
            let hostId: String
            enum CodingKeys: String, CodingKey {
                case botId = "bot_id"
                case hostId = "host_id"
            }
        }
        struct Body: Encodable { let executionTarget: Target
            enum CodingKeys: String, CodingKey { case executionTarget = "execution_target" }
        }
        _ = try await putJSON("/channels/\(channelId)/profile/code",
            body: Body(executionTarget: Target(botId: botId, hostId: hostId)), as: JSONValue.self)
    }

    func listFleetAudit() async throws -> [FleetAuditEventDto] {
        try await getJSON("/fleet/audit?limit=100", as: FleetAuditListDto.self).events
    }

    func disableBot(botId: String) async throws {
        try await postEmpty("/bots/\(botId)/disable")
    }

    func enableBot(botId: String) async throws {
        try await postEmpty("/bots/\(botId)/enable")
    }

    func deleteBot(botId: String) async throws {
        try await deleteEmpty("/bots/\(botId)")
    }

    func updateBotProfile(botId: String, displayName: String?, description: String?) async throws {
        _ = try await patchJSON(
            "/bots/\(botId)/profile",
            body: UpdateBotProfileRequest(displayName: displayName, description: description),
            as: JSONValue.self
        )
    }

    // MARK: Bot identity and Host pairing
    //
    // The phone can create a bot and pair hosts, but never runs the
    // connector — see the AgentType/HostPairingDto note in DTOs.swift. Every
    // call here exists to produce something the user carries to a real host.

    func createBot(username: String, displayName: String?) async throws -> BotDto {
        try await postJSON(
            "/bots",
            body: CreateBotRequest(
                username: username,
                displayName: displayName
            ),
            as: BotDto.self
        )
    }

    /// Create a pending host. Its pairing code is returned once.
    func createHost(botId: String, agentType: AgentType) async throws -> HostPairingDto {
        try await postJSON(
            "/bots/\(botId)/hosts",
            body: ["agent_type": agentType.rawValue],
            as: HostPairingDto.self
        )
    }

    func pairingHosts(botId: String, pairingId: String?) async throws -> PairingHosts {
        let query = pairingId.map { [URLQueryItem(name: "pairing_id", value: $0)] } ?? []
        return try await getJSON("/bots/\(botId)/hosts", query: query, as: PairingHosts.self)
    }

    func cancelPairing(botId: String, hostId: String) async throws {
        try await deleteEmpty("/bots/\(botId)/hosts/\(hostId)/pairing")
    }

    func pairingGuidance() async throws -> PairingGuidanceDto {
        try await getJSON("/hosts/guidance", as: PairingGuidanceDto.self)
    }

    func connectorDiscovery() async throws -> ConnectorDiscoveryDto {
        try await getJSON("/ops/connector-discovery", as: ConnectorDiscoveryDto.self)
    }

    func botStatus(botId: String) async throws -> BotStatusDto {
        try await getJSON("/bots/\(botId)/status", as: BotStatusDto.self)
    }

    // MARK: Create channel / DM

    func createChannel(
        workspaceId: String,
        name: String,
        isPrivate: Bool,
        voiceEnabled: Bool = false,
        purpose: String?
    ) async throws -> ChannelDto {
        try await postJSON(
            "/channels",
            body: ChannelCreateRequest(
                workspaceId: workspaceId,
                name: name,
                type: isPrivate ? "private" : "public",
                kind: "text",
                features: voiceEnabled ? ["voice"] : [],
                purpose: purpose
            ),
            as: ChannelDto.self
        )
    }

    func createDM(botId: String) async throws -> ChannelDto {
        try await postJSON("/channels/dm", body: DmCreateRequest(targetBotId: botId), as: ChannelDto.self)
    }

    func createDM(userId: String) async throws -> ChannelDto {
        try await postJSON("/channels/dm", body: DmCreateRequest(targetUserId: userId), as: ChannelDto.self)
    }

    // MARK: Push devices (OS notifications)

    func registerDevice(token: String, name: String?) async throws {
        struct Body: Encodable {
            let pushToken: String
            let platform: String
            let deviceName: String?
            enum CodingKeys: String, CodingKey {
                case pushToken = "push_token"
                case platform
                case deviceName = "device_name"
            }
        }
        _ = try await postJSON(
            "/users/me/devices",
            body: Body(pushToken: token, platform: "ios", deviceName: name),
            as: OkResponse.self
        )
    }

    func deleteDevice(token: String) async throws {
        try await deleteEmpty("/users/me/devices/\(token)")
    }

    // MARK: ViewBoard (Audit)

    func permissionAudit(channelId: String, limit: Int = 50) async throws -> [AuditEvent] {
        let query = [URLQueryItem(name: "limit", value: String(limit))]
        return try await getJSON("/channels/\(channelId)/permissions/audit", query: query, as: AuditResponse.self).events
    }

    // MARK: Sessions & bot settings

    func listSessions(channelId: String, botId: String) async throws -> [SessionInfo] {
        try await getJSON("/channels/\(channelId)/bots/\(botId)/sessions", as: SessionListResponse.self).sessions
    }

    func createSession(channelId: String, botId: String) async throws -> CreateSessionResponse {
        try await postJSON(
            "/channels/\(channelId)/bots/\(botId)/sessions",
            body: [String: String](), as: CreateSessionResponse.self
        )
    }

    func closeSession(channelId: String, botId: String, sessionId: String) async throws {
        try await deleteEmpty("/channels/\(channelId)/bots/\(botId)/sessions/\(sessionId)")
    }

    func setPrimarySession(channelId: String, botId: String, sessionId: String) async throws {
        _ = try await postJSON(
            "/channels/\(channelId)/bots/\(botId)/sessions/\(sessionId)/primary",
            body: [String: String](), as: OkResponse.self
        )
    }

    func sessionControls(channelId: String, botId: String) async throws -> SessionControls {
        try await getJSON("/channels/\(channelId)/bots/\(botId)/session-controls", as: SessionControls.self)
    }

    func setSessionMode(channelId: String, botId: String, sessionId: String, mode: String) async throws {
        _ = try await postJSON("/channels/\(channelId)/bots/\(botId)/sessions/\(sessionId)/mode", body: ["mode": mode], as: OkResponse.self)
    }

    func setSessionConfig(channelId: String, botId: String, sessionId: String, configId: String, value: String) async throws {
        _ = try await postJSON(
            "/channels/\(channelId)/bots/\(botId)/sessions/\(sessionId)/config-option",
            body: SetConfigOptionRequest(configId: configId, value: value),
            as: OkResponse.self
        )
    }

    func botPermissions(botId: String) async throws -> BotPermissionsDto {
        try await getJSON("/bots/\(botId)/permissions", as: BotPermissionsDto.self)
    }

    func setBotPosture(botId: String, mode: String) async throws {
        _ = try await putJSON(
            "/bots/\(botId)/permissions/posture", body: ["permission_mode": mode], as: OkResponse.self
        )
    }

    func setBotConfigOption(botId: String, configId: String, value: String) async throws {
        _ = try await putJSON(
            "/bots/\(botId)/permissions/config-option",
            body: SetConfigOptionRequest(configId: configId, value: value), as: OkResponse.self
        )
    }

    // MARK: Activity Stacks

    func listActivityStacks(channelId: String) async throws -> ChannelStacksSnapshotDto {
        try await getJSON("/channels/\(channelId)/activity-stacks", as: ChannelStacksSnapshotDto.self)
    }

    func createActivityStack(
        channelId: String,
        typeKey: String,
        title: String,
        status: String? = nil,
        meta: [String: JSONValue]? = nil
    ) async throws -> ActivityStackDto {
        try await postJSON(
            "/channels/\(channelId)/activity-stacks",
            body: CreateActivityStackRequest(typeKey: typeKey, title: title, status: status, meta: meta),
            as: ActivityStackResponseDto.self
        ).stack
    }

    func updateActivityStack(
        channelId: String,
        stackId: String,
        title: String? = nil,
        status: String? = nil,
        typeKey: String? = nil,
        metaPatch: [String: JSONValue]? = nil,
        expectedRevision: Int64? = nil
    ) async throws -> ActivityStackDto {
        try await patchJSON(
            "/channels/\(channelId)/activity-stacks/\(stackId)",
            body: UpdateActivityStackRequest(
                title: title,
                status: status,
                typeKey: typeKey,
                metaPatch: metaPatch,
                expectedRevision: expectedRevision
            ),
            as: ActivityStackResponseDto.self
        ).stack
    }

    func deleteActivityStack(channelId: String, stackId: String) async throws {
        try await deleteEmpty("/channels/\(channelId)/activity-stacks/\(stackId)")
    }

    func attachActivityStackItem(
        channelId: String,
        stackId: String,
        nodeKind: String,
        targetId: String,
        titleOverride: String? = nil
    ) async throws -> ActivityStackItemDto {
        try await postJSON(
            "/channels/\(channelId)/activity-stacks/\(stackId)/items",
            body: AttachActivityStackItemRequest(
                nodeKind: nodeKind,
                targetId: targetId,
                titleOverride: titleOverride,
                attributionSource: "manual"
            ),
            as: ActivityStackItemResponseDto.self
        ).item
    }

    func detachActivityStackItem(channelId: String, stackId: String, itemId: String) async throws {
        try await deleteEmpty("/channels/\(channelId)/activity-stacks/\(stackId)/items/\(itemId)")
    }

    func linkActivityStackNodes(
        channelId: String,
        sourceItemId: String,
        targetItemId: String,
        relation: String
    ) async throws -> ActivityStackLinkDto {
        try await postJSON(
            "/channels/\(channelId)/activity-stacks/links",
            body: LinkActivityStackNodesRequest(
                sourceItemId: sourceItemId,
                targetItemId: targetItemId,
                relation: relation
            ),
            as: ActivityStackLinkResponseDto.self
        ).link
    }

    func unlinkActivityStackNodes(channelId: String, linkId: String) async throws {
        try await deleteEmpty("/channels/\(channelId)/activity-stacks/links/\(linkId)")
    }
}


extension APIClient: SubmissionTransport {
    func submissionScope(_ channelId: String) throws -> SubmissionScope {
        guard let accountId, token != nil, baseURL.user == nil, baseURL.password == nil else { throw APIError.unauthorized }
        return SubmissionScope(server: baseURL.absoluteString, account: accountId, channel: channelId)
    }
    func submit(_ pending: PendingSubmission) async throws -> Data {
        guard try submissionScope(pending.scope.channel) == pending.scope else { throw APIError.unauthorized }
        return try await send(makeRequest("POST", "/channels/\(pending.scope.channel)/messages", body: pending.request, apiVersion: "v2"))
    }
    func lookup(_ pending: PendingSubmission) async throws -> Data {
        guard try submissionScope(pending.scope.channel) == pending.scope else { throw APIError.unauthorized }
        return try await send(makeRequest("GET", "/channels/\(pending.scope.channel)/submissions/\(pending.id)", apiVersion: "v2"))
    }
    func pendingSubmission(channelId: String) async throws -> PendingSubmission? {
        try await submissionOutbox?.pending(submissionScope(channelId))
    }
    func recoverSubmission(channelId: String, reviewed: Bool = false, expectedID: String? = nil) async throws -> MessageDto? {
        guard let submissionOutbox else { return nil }
        let scope = try submissionScope(channelId)
        do {
            guard let receipt = try await submissionOutbox.recover(scope, reviewed: reviewed, expectedID: expectedID, using: self) else { return nil }
            return try await resolveSubmissionMessage(scope, receipt: receipt)
        } catch { throw Self.consentError(error) }
    }
    func dismissTerminalSubmission(channelId: String) async throws {
        try await submissionOutbox?.dismissTerminal(submissionScope(channelId))
    }
    private func resolveSubmissionMessage(_ scope: SubmissionScope, receipt: CheersChatV2SubmissionReceipt) async throws -> MessageDto {
        let message = try await getJSON("/channels/\(scope.channel)/messages/\(receipt.messageID)", as: MessageDto.self)
        guard message.msgId == receipt.messageID, message.channelId == scope.channel else { throw OutboxError.invalidReceipt }
        try await submissionOutbox?.acknowledge(scope, id: receipt.submissionID)
        return message
    }
    private static func isUncertainSubmission(_ error: Error) -> Bool {
        if let error = error as? APIError {
            switch error { case .transport, .decoding: return true; default: return false }
        }
        if let error = error as? SubmissionFailure { return error.status >= 500 }
        if let value = error as? OutboxError, case .invalidReceipt = value { return true }
        return false
    }
    private static func consentError(_ error: Error) -> Error {
        var options = SwiftProtobuf.JSONDecodingOptions(); options.ignoreUnknownFields = true
        guard let failure = error as? SubmissionFailure, failure.code == "AI_CONSENT_REQUIRED", let data = failure.details,
              let envelope = try? CheersChatV2ErrorEnvelope(jsonUTF8Data: data, options: options), !envelope.error.aiDisclosures.isEmpty else { return error }
        return APIError.aiConsentRequired(envelope.error.aiDisclosures.map {
            AIDataDisclosure(botId: $0.botID, botName: $0.botName, providerName: $0.hasProviderName ? $0.providerName : nil,
                             privacyURL: $0.hasPrivacyURL ? $0.privacyURL : nil, dataUse: $0.hasDataUse ? $0.dataUse : nil,
                             policyVersion: $0.policyVersion, consented: false)
        })
    }
}

extension SendMessageRequest {
    func submissionRequest() throws -> CheersChatV2SendMessageRequest {
        var result = CheersChatV2SendMessageRequest()
        if let forward {
            var value = CheersChatV2ForwardContent(); value.sourceChannelID = forward.sourceChannelId
            value.messageIds = forward.messageIds
            result.forward = value
        } else {
            guard msgType == nil || msgType == "text" else { throw APIError.http(status: 400, detail: "Unsupported message content.") }
            var value = CheersChatV2TextContent(); value.content = content; result.text = value
        }
        if let replyToMsgId { result.replyToMsgID = replyToMsgId }
        if let sessionId { result.sessionID = sessionId }
        result.fileIds = fileIds ?? []; result.mentionIds = mentionIds ?? []; result.mentionNames = mentionNames ?? []
        if let prompt = contextBundle?.prompt { result.contextPrompt = prompt }
        result.contextRefs = try (contextBundle?.items ?? []).map { item in
            var read = CheersChatV2ReadReference(); read.verb = item.verb
            read.paramsJson = try item.encodedParamsJSON()
            var reference = CheersChatV2ContextReference(); reference.read = read
            if let label = item.label { reference.label = label }
            return reference
        }
        return result
    }
}
