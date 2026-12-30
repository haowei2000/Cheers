#if DEBUG
import Foundation
import SwiftUI
import Combine
import UIKit

/// Production ChatView/ChatModel/APIClient with a deterministic HTTP boundary.
/// Only enabled by the explicit UI-test launch argument; no external service is contacted.
private final class SubmissionFixtureWire: @unchecked Sendable {
    let lock = NSLock()
    var mode = "delayed"
    var posts: [Data] = []
    var grants = 0
    var grantedPolicies: [String] = []
    var accepted = false
    var held: [SubmissionFixtureProtocol] = []
    func withLock<T>(_ body: (SubmissionFixtureWire) -> T) -> T {
        lock.lock(); defer { lock.unlock() }; return body(self)
    }
    func release() {
        let pending = withLock { value in value.mode = "committed"; let held = value.held; value.held = []; return held }
        pending.forEach { $0.respond(201, $0.receipt()) }
    }
    var status: String {
        withLock { value in
            let object = value.posts.last.flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] }
            let refs = (object?["context_refs"] as? [[String: Any]] ?? []).compactMap {
                ($0["read"] as? [String: Any])?["verb"] as? String
            }
            let context = refs.isEmpty ? "" : "; refs: " + refs.joined(separator: ",")
            let policies = value.grantedPolicies.isEmpty ? "" : "; policies: " + value.grantedPolicies.joined(separator: ",")
            if value.mode == "targets", let post = value.posts.last, object?["session_id"] == nil {
                return "Auto request: " + post.base64EncodedString()
            }
            let target = (object?["session_id"] as? String).map { "; target: " + $0 } ?? ""
            return "Posts: \(value.posts.count); grants: \(value.grants); identical: \(value.posts.count < 2 || value.posts.first == value.posts.last)" + context + policies + target
        }
    }
}

final class SubmissionFixtureProtocol: URLProtocol, @unchecked Sendable {
    fileprivate static let wire = SubmissionFixtureWire()
    static let changed = Notification.Name("CheersSubmissionFixtureChanged")
    // URLProtocol instances can reuse an earlier request's memory address.
    // Cancellation belongs to this instance, never to a process-wide address set.
    private var cancelled = false
    override class func canInit(with request: URLRequest) -> Bool { request.url?.host == "submission-fixture.test" }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() { Self.wire.withLock { _ in cancelled = true } }
    override func startLoading() {
        let path = request.url!.path
        if path.hasSuffix("/ai-consent") {
            let object = try? JSONSerialization.jsonObject(with: bodyData()) as? [String: Any]
            let version = object?["policy_version"] as? String ?? ""
            let permitted = Self.wire.withLock { value in
                if value.mode == "grant-policy-change" {
                    value.mode = "policy-updated"
                    return false
                } else if value.mode == "policy-change" {
                    guard version == "1" else { return false }
                    value.mode = "policy-updated"
                } else if value.mode == "policy-updated" {
                    guard version == "2" else { return false }
                    value.mode = "committed"
                } else { value.mode = "committed" }
                value.grants += 1
                value.grantedPolicies.append(version)
                return true
            }
            guard permitted else { respond(409, #"{"error":{"code":"POLICY_CHANGED","message":"Review the current policy"}}"#); return }
            NotificationCenter.default.post(name: Self.changed, object: nil)
            respond(200, #"{"consented":true}"#); return
        }
        if request.httpMethod == "POST", path.contains("/api/v2/") {
            let data = bodyData()
            let mode = Self.wire.withLock { value in
                value.posts.append(data)
                if !["consent", "policy-change", "grant-policy-change", "policy-updated"].contains(value.mode) { value.accepted = true }
                return value.mode
            }
            NotificationCenter.default.post(name: Self.changed, object: nil)
            if mode == "consent" {
                respond(428, #"{"error":{"code":"AI_CONSENT_REQUIRED","message":"Review sharing","ai_disclosures":[{"bot_id":"00000000-0000-4000-8000-000000000003","bot_name":"Fixture","provider_name":"Local fixture","policy_version":"1"}]}}"#)
            } else if ["policy-change", "grant-policy-change", "policy-updated"].contains(mode) {
                let updated = mode == "policy-updated"
                let body: [String: Any] = ["error": [
                    "code": "AI_CONSENT_REQUIRED", "message": "Review sharing",
                    "ai_disclosures": [["bot_id": "00000000-0000-4000-8000-000000000003", "bot_name": "Fixture",
                        "provider_name": "Local fixture", "policy_version": updated ? "2" : "1",
                        "data_use": updated ? "Updated policy requires review" : "Original policy"]]
                ]]
                respond(428, String(decoding: try! JSONSerialization.data(withJSONObject: body), as: UTF8.self))
            } else if mode == "offline" { client?.urlProtocol(self, didFailWithError: URLError(.networkConnectionLost)) }
            else if mode == "delayed" {
                let held = Self.wire.withLock { value in
                    guard value.mode == "delayed" else { return false }
                    value.held.append(self); return true
                }
                if !held { respond(201, receipt()) }
            }
            else { respond(201, receipt()) }
            return
        }
        if path.contains("/submissions/") {
            let (mode, accepted) = Self.wire.withLock { ($0.mode, $0.accepted) }
            if mode == "offline" { client?.urlProtocol(self, didFailWithError: URLError(.networkConnectionLost)) }
            else if !accepted { respond(404, #"{"error":{"code":"SUBMISSION_UNKNOWN","message":"Unknown"}}"#) }
            else { respond(200, receipt(id: request.url!.lastPathComponent)) }
            return
        }
        let channel = ProcessInfo.processInfo.environment["CHEERS_SUBMISSION_CHANNEL"]!
        if path.hasSuffix("/messages/00000000-0000-4000-8000-000000000002") {
            respond(200, """
            {"msg_id":"00000000-0000-4000-8000-000000000002","channel_id":"\(channel)","sender_type":"user","sender_id":"submission-ui-fixture","content":"Original","channel_seq":1}
            """); return
        }
        if Self.wire.withLock({ $0.mode == "targets" }) {
            if path.hasSuffix("/members") {
                respond(200, #"[{"member_id":"00000000-0000-4000-8000-000000000003","member_type":"bot","display_name":"Assistant"}]"#)
                return
            }
            if path.hasSuffix("/sessions") {
                respond(200, #"{"sessions":[{"session_id":"aaaaaaaa-0000-4000-8000-000000000001","role":"other","status":"idle"},{"session_id":"bbbbbbbb-0000-4000-8000-000000000002","role":"primary","is_primary":true}]}"#)
                return
            }
            if path.hasSuffix("/messages") {
                let rows = (1...60).map { index in
                    #"{"msg_id":"row-\#(index)","channel_id":"\#(channel)","channel_seq":\#(index),"sender_type":"bot","sender_id":"00000000-0000-4000-8000-000000000003","content":"History \#(index)"}"#
                }
                respond(200, #"{"messages":[\#(rows.joined(separator: ","))],"meta":{}}"#)
                return
            }
        }
        if path.hasSuffix("/messages") { respond(200, #"{"messages":[],"meta":{}}"#); return }
        if path.hasSuffix("/members") { respond(200, "[]"); return }
        if path.hasSuffix("/sessions") { respond(200, #"{"sessions":[]}"#); return }
        respond(200, "{}")
    }
    private func bodyData() -> Data {
        if let data = request.httpBody { return data }
        guard let stream = request.httpBodyStream else { preconditionFailure("fixture request has no body") }
        stream.open(); defer { stream.close() }
        var data = Data(); var buffer = [UInt8](repeating: 0, count: 4096)
        while stream.hasBytesAvailable {
            let count = stream.read(&buffer, maxLength: buffer.count)
            if count <= 0 { break }; data.append(contentsOf: buffer.prefix(count))
        }
        return data
    }
    func receipt(id: String? = nil) -> String {
        let stored = Self.wire.withLock { $0.posts.last }
        let object = stored.flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] }
        let submission = id ?? (object?["submission_id"] as? String) ?? ""
        return """
        {"submission_id":"\(submission)","message_id":"00000000-0000-4000-8000-000000000002","submission_status":"COMMITTED","accepted_at":"2026-12-28T00:00:00Z"}
        """
    }
    func respond(_ status: Int, _ body: String) {
        guard !Self.wire.withLock({ _ in cancelled }) else { return }
        client?.urlProtocol(self, didReceive: HTTPURLResponse(url: request.url!, statusCode: status, httpVersion: nil, headerFields: ["Content-Type":"application/json"])!, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(body.utf8)); client?.urlProtocolDidFinishLoading(self)
    }
}

@MainActor
struct SubmissionRecoveryFixtureView: View {
    @State private var app: AppModel
    @State private var model: ChatModel
    @State private var status = "Posts: 0; grants: 0; identical: true"
    init() {
        let environment = ProcessInfo.processInfo.environment
        if ProcessInfo.processInfo.arguments.contains("-ui-testing-disable-animations") {
            // These cases deliberately hold a receipt while editing a draft.
            // UIKit animations can keep XCTest waiting for quiescence on iPad
            // despite an idle main thread. Keep the network boundary held;
            // remove animation timing only from this explicit DEBUG fixture.
            UIView.setAnimationsEnabled(false)
        }
        precondition(UUID(uuidString: environment["CHEERS_SUBMISSION_CHANNEL"] ?? "") != nil)
        SubmissionFixtureProtocol.wire.withLock {
            $0.mode = environment["CHEERS_SUBMISSION_MODE"] ?? "delayed"
            // Relaunch case represents a server commit surviving client death.
            // Granting consent within a running process never creates a commit.
            $0.accepted = $0.mode == "committed"
        }
        let config = URLSessionConfiguration.ephemeral
        let app: AppModel
        if environment["CHEERS_SUBMISSION_MODE"] == "live" {
            let root = environment["CHEERS_NATIVE_GATEWAY"] ?? ""
            let url = URL(string: root)
            let session = try! NativeAcceptanceTransport.session(root: url!, certificateSHA256: environment["CHEERS_NATIVE_TLS_SHA256"])
            app = AppModel.submissionUITestApp(networkSession: session, base: root + "/api/v1",
                account: environment["CHEERS_NATIVE_USER"]!, accessToken: environment["CHEERS_NATIVE_TOKEN"]!)
        } else {
            config.protocolClasses = [SubmissionFixtureProtocol.self]
            app = AppModel.submissionUITestApp(networkSession: URLSession(configuration: config))
        }
        let channelJSON = """
        {"channel_id":"\(environment["CHEERS_SUBMISSION_CHANNEL"]!)","name":"Recovery","type":"private"}
        """
        let channel = try! JSONDecoder().decode(ChannelDto.self, from: Data(channelJSON.utf8))
        _app = State(initialValue: app)
        _model = State(initialValue: ChatModel(channel: channel))
    }
    var body: some View {
        // The native navigation container owns the full screen. Fixture
        // controls belong inside its content, so they cannot move the chat's
        // title and trailing toolbar below the normal navigation position.
        NavigationStack {
            VStack {
                Text(status).accessibilityIdentifier("submission-fixture-status")
                Button("Release fixture response") { SubmissionFixtureProtocol.wire.release() }
                ChatView(model: model)
            }
        }
        .environment(app)
        .onReceive(NotificationCenter.default.publisher(for: SubmissionFixtureProtocol.changed).receive(on: RunLoop.main)) { _ in
            status = SubmissionFixtureProtocol.wire.status
        }
    }
}
#endif
