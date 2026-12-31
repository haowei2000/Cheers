import Foundation
import CryptoKit
import CheersContracts
import SwiftProtobuf

public struct SubmissionScope: Codable, Hashable, Sendable {
    public let server: String
    public let account: String
    public let channel: String
    public init(server: String, account: String, channel: String) {
        self.server = server; self.account = account; self.channel = channel
    }
}

public struct SubmissionFailure: Error, LocalizedError, Codable, Sendable {
    public let status: Int
    public let code: String
    public let message: String
    public let details: Data?
    public init(status: Int, code: String, message: String, details: Data? = nil) {
        self.status = status; self.code = code; self.message = message; self.details = details
    }
    public var errorDescription: String? { message }
    var definitive: Bool {
        switch code {
        case "", "UNEXPECTED_RESPONSE": return false
        case "BOT_UNAVAILABLE": return status == 409
        case "REPLY_UNAVAILABLE": return status == 404
        case "REFERENCE_UNAVAILABLE": return status == 403
        default: return [400, 413, 415, 422, 428].contains(status)
        }
    }
}

public enum OutboxError: Error, LocalizedError {
    case busy, unresolvedDraft, invalidReceipt, blocked(String), noPending, accountRemoved
    public var errorDescription: String? {
        switch self {
        case .busy: return "The previous send is still being checked."
        case .unresolvedDraft: return "Check the previous send before sending an edited draft."
        case .invalidReceipt: return "The server returned an unexpected receipt. Check the original send again."
        case .blocked(let code): return "The previous send needs attention (\(code))."
        case .noPending: return "There is no pending send."
        case .accountRemoved: return "The account was deleted. Pending sends cannot resume."
        }
    }
}

public struct PendingSubmission: Codable, Sendable {
    public let scope: SubmissionScope
    public let id: String
    public let request: Data
    public let draftText: String?
    public var receipt: Data?
    public var terminalCode: String?
    public var rejection: SubmissionFailure?
    public var originalText: String? {
        draftText ?? (try? CheersChatV2SendMessageRequest(jsonUTF8Data: request))?.text.content
    }
}

public protocol SubmissionTransport: Sendable {
    func submit(_ pending: PendingSubmission) async throws -> Data
    func lookup(_ pending: PendingSubmission) async throws -> Data
}

/// One unresolved send per channel. Exact request bytes are persisted before I/O.
/// Credentials and resolved resource contents never enter this store.
public actor SubmissionOutbox {
    private let directory: URL
    private var active: Set<SubmissionScope> = []
    private var erasedAccounts: Set<String> = []
    public init(directory: URL? = nil) {
        self.directory = directory ?? FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("Cheers/MessageSubmissions", isDirectory: true)
    }
    private func partition(server: String, account: String) throws -> URL {
        let identity = try JSONEncoder().encode([server, account])
        let key = SHA256.hash(data: identity).map { String(format: "%02x", $0) }.joined()
        return directory.appendingPathComponent(key, isDirectory: true)
    }
    private func file(_ scope: SubmissionScope) throws -> URL {
        let channel = SHA256.hash(data: Data(scope.channel.utf8)).map { String(format: "%02x", $0) }.joined()
        return try partition(server: scope.server, account: scope.account).appendingPathComponent(channel + ".json")
    }
    public func eraseAccount(server: String, account: String) throws {
        let location = try partition(server: server, account: account)
        erasedAccounts.insert(location.lastPathComponent)
        if FileManager.default.fileExists(atPath: location.path) {
            try FileManager.default.removeItem(at: location)
        }
    }
    public func pending(_ scope: SubmissionScope) throws -> PendingSubmission? {
        let url = try file(scope)
        guard FileManager.default.fileExists(atPath: url.path) else { return nil }
        var value = try JSONDecoder().decode(PendingSubmission.self, from: Data(contentsOf: url))
        guard value.scope == scope,
              let identifier = UUID(uuidString: value.id),
              value.id.split(separator: "-").count == 5,
              value.id.split(separator: "-")[2].first == "7",
              ["8", "9", "a", "b"].contains(String(value.id.split(separator: "-")[3].prefix(1)).lowercased()),
              identifier.uuidString.lowercased() == value.id,
              let request = try? CheersChatV2SendMessageRequest(jsonUTF8Data: value.request),
              request.submissionID == value.id, request.body != nil else { throw OutboxError.invalidReceipt }
        if let saved = value.receipt { _ = try receipt(saved, for: value) }
        if value.rejection?.definitive == false { value.rejection = nil }
        return value
    }
    private func persist(_ value: PendingSubmission) throws {
        let owner = try partition(server: value.scope.server, account: value.scope.account)
        guard !erasedAccounts.contains(owner.lastPathComponent) else { throw OutboxError.accountRemoved }
        try FileManager.default.createDirectory(at: owner, withIntermediateDirectories: true,
                                               attributes: [.posixPermissions: 0o700])
        var location = directory
        var attributes = URLResourceValues(); attributes.isExcludedFromBackup = true
        try location.setResourceValues(attributes)
        let data = try JSONEncoder().encode(value)
        #if os(iOS)
        try data.write(to: file(value.scope), options: [.atomic, .completeFileProtection])
        #else
        try data.write(to: file(value.scope), options: .atomic)
        #endif
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file(value.scope).path)
    }
    public func acknowledge(_ scope: SubmissionScope, id: String) throws {
        // Duplicate materializers may finish after another caller has acknowledged
        // this commit. Their acknowledgement must never erase a later send.
        guard let value = try pending(scope), value.id == id else { return }
        guard value.receipt != nil else { throw OutboxError.invalidReceipt }
        try FileManager.default.removeItem(at: file(scope))
    }
    public func dismissTerminal(_ scope: SubmissionScope) throws {
        guard !active.contains(scope) else { throw OutboxError.busy }
        guard let value = try pending(scope), let code = value.terminalCode, ["SUBMISSION_EXPIRED", "SUBMISSION_DELETED"].contains(code) else {
            throw OutboxError.unresolvedDraft
        }
        try FileManager.default.removeItem(at: file(scope))
    }
    public func send(_ scope: SubmissionScope, request: CheersChatV2SendMessageRequest, draftText: String? = nil,
                     using transport: any SubmissionTransport,
                     recoveringUncertain uncertain: @Sendable (Error) -> Bool = { _ in false }) async throws -> CheersChatV2SubmissionReceipt {
        guard active.insert(scope).inserted else { throw OutboxError.busy }
        defer { active.remove(scope) }
        if let saved = try pending(scope) {
            var retry = request; retry.submissionID = saved.id
            if try retry.jsonUTF8Data() == saved.request {
                var reviewed = saved; reviewed.rejection = nil
                try persist(reviewed)
                return try await resolveWithRecovery(reviewed, lookupFirst: true, transport: transport, uncertain: uncertain)
            }
            guard saved.rejection != nil, saved.receipt == nil, saved.terminalCode == nil else { throw OutboxError.unresolvedDraft }
            // An explicit edited send can replace a definitively refused request.
            // An uncertain or committed request can never take this path.
        }
        var request = request; request.submissionID = Self.uuidV7()
        let value = PendingSubmission(scope: scope, id: request.submissionID,
                                      request: try request.jsonUTF8Data(), draftText: draftText, receipt: nil, terminalCode: nil, rejection: nil)
        try persist(value)
        return try await resolveWithRecovery(value, lookupFirst: false, transport: transport, uncertain: uncertain)
    }
    public func recover(_ scope: SubmissionScope, reviewed: Bool = false, expectedID: String? = nil, using transport: any SubmissionTransport) async throws -> CheersChatV2SubmissionReceipt? {
        guard active.insert(scope).inserted else { throw OutboxError.busy }
        defer { active.remove(scope) }
        guard var saved = try pending(scope) else { return nil }
        if let expectedID, saved.id != expectedID { throw OutboxError.unresolvedDraft }
        if let rejection = saved.rejection, !reviewed { throw rejection }
        saved.rejection = nil; try persist(saved)
        return try await resolve(saved, lookupFirst: true, transport: transport)
    }
    private func resolveWithRecovery(_ saved: PendingSubmission, lookupFirst: Bool,
                                     transport: any SubmissionTransport,
                                     uncertain: @Sendable (Error) -> Bool) async throws -> CheersChatV2SubmissionReceipt {
        do { return try await resolve(saved, lookupFirst: lookupFirst, transport: transport) }
        catch {
            guard !Task.isCancelled, uncertain(error) else { throw error }
            // Keep the scope active and use this exact intent across the failure
            // and lookup. Never pick up a newer channel slot after yielding.
            let current = try pending(saved.scope)
            guard let current, current.id == saved.id else { throw error }
            return try await resolve(current, lookupFirst: true, transport: transport)
        }
    }
    private func receipt(_ data: Data, for pending: PendingSubmission) throws -> CheersChatV2SubmissionReceipt {
        var options = SwiftProtobuf.JSONDecodingOptions(); options.ignoreUnknownFields = true
        let receipt = try CheersChatV2SubmissionReceipt(jsonUTF8Data: data, options: options)
        guard receipt.submissionID == pending.id, receipt.submissionStatus == "COMMITTED",
              UUID(uuidString: receipt.messageID) != nil, receipt.hasAcceptedAt,
              receipt.acceptedTargets.allSatisfy({ UUID(uuidString:$0.botID) != nil && UUID(uuidString:$0.sessionID) != nil && UUID(uuidString:$0.turnID) != nil }) else {
            throw OutboxError.invalidReceipt
        }
        return receipt
    }
    private func resolve(_ pending: PendingSubmission, lookupFirst: Bool,
                         transport: any SubmissionTransport) async throws -> CheersChatV2SubmissionReceipt {
        if let code = pending.terminalCode { throw OutboxError.blocked(code) }
        // A locally persisted commit is already proof. Never resubmit it just
        // because subsequent message fetching or network access failed.
        var updated = pending
        var attemptedSubmission = false
        do {
            if let saved = pending.receipt {
                if lookupFirst { return try receipt(await transport.lookup(pending), for: pending) }
                return try receipt(saved, for: pending)
            }
            let data: Data
            if lookupFirst {
                do { data = try await transport.lookup(pending) }
                catch let failure as SubmissionFailure where failure.status == 404 && failure.code == "SUBMISSION_UNKNOWN" {
                    attemptedSubmission = true
                    data = try await transport.submit(pending)
                }
            } else { attemptedSubmission = true; data = try await transport.submit(pending) }
            let decoded = try receipt(data, for: pending)
            updated.receipt = data
            try persist(updated)
            return decoded
        } catch let failure as SubmissionFailure {
            if ["SUBMISSION_EXPIRED", "SUBMISSION_DELETED", "IDEMPOTENCY_CONFLICT"].contains(failure.code) {
                updated.terminalCode = failure.code; try persist(updated)
            } else if attemptedSubmission && pending.receipt == nil && failure.definitive {
                // Preserve the draft and refusal across relaunch. Only an explicit
                // reviewed retry or edited send can replace a definitive refusal.
                // Permission failures, missing access, rate limits and transport
                // failures retain the identity for later recovery.
                updated.rejection = failure
                try persist(updated)
            }
            throw failure
        }
    }
    public static func uuidV7(now: Date = Date()) -> String {
        let millis = UInt64(max(0, now.timeIntervalSince1970 * 1000))
        var random = UUID().uuid
        var bytes = withUnsafeBytes(of: &random) { Array($0) }
        for index in 0..<6 { bytes[index] = UInt8(truncatingIfNeeded: millis >> ((5-index)*8)) }
        bytes[6] = (bytes[6] & 15) | 0x70; bytes[8] = (bytes[8] & 63) | 0x80
        return bytes.withUnsafeBytes { UUID(uuid: $0.load(as: uuid_t.self)).uuidString.lowercased() }
    }
}
