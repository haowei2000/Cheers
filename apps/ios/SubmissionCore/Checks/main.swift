import Foundation
import CheersSubmissionCore
import CheersContracts

func require(_ value: Bool, _ label: String) { precondition(value, label) }
func message(_ text: String = "Original instruction") -> CheersChatV2SendMessageRequest {
    var request = CheersChatV2SendMessageRequest()
    var content = CheersChatV2TextContent(); content.content = text; request.text = content
    request.sessionID = "00000000-0000-4000-8000-000000000003"
    request.replyToMsgID = "00000000-0000-4000-8000-000000000004"
    request.fileIds = ["00000000-0000-4000-8000-000000000005"]
    return request
}
actor Transport: SubmissionTransport {
    enum Lookup: Sendable { case committed, unknown, denied, deleted, conflict, invalid }
    let directory: URL
    var lost = false
    var refusal: SubmissionFailure?
    func refuse(_ failure: SubmissionFailure?) { refusal = failure }
    var reject = false
    var lookupMode: Lookup = .committed
    var log: [String] = []
    var requests: [Data] = []
    init(_ directory: URL) { self.directory = directory }
    func configure(lost: Bool = false, reject: Bool = false, lookup: Lookup = .committed) {
        self.lost = lost; self.reject = reject; lookupMode = lookup
    }
    func snapshot() -> ([String], [Data]) { (log, requests) }
    func response(_ pending: PendingSubmission) -> Data {
        Data("""
        {"submission_id":"\(pending.id)","message_id":"00000000-0000-4000-8000-000000000002","submission_status":"COMMITTED","accepted_at":"2026-12-28T12:00:00Z","future_optional_field":true}
        """.utf8)
    }
    func submit(_ pending: PendingSubmission) async throws -> Data {
        let persisted = try await SubmissionOutbox(directory: directory).pending(pending.scope)
        require(persisted?.id == pending.id && persisted?.request == pending.request, "persist before POST")
        log.append("POST"); requests.append(pending.request)
        if lost { lost = false; throw URLError(.networkConnectionLost) }
        if let refusal { throw refusal }
        if reject { throw SubmissionFailure(status: 428, code: "AI_CONSENT_REQUIRED", message: "Review consent") }
        return response(pending)
    }
    func lookup(_ pending: PendingSubmission) async throws -> Data {
        log.append("GET")
        switch lookupMode {
        case .committed: return response(pending)
        case .invalid: throw SubmissionFailure(status:400,code:"INVALID_ARGUMENT",message:"Lookup refused")
        case .unknown: throw SubmissionFailure(status:404, code:"SUBMISSION_UNKNOWN", message:"Unknown")
        case .denied: throw SubmissionFailure(status:403, code:"PERMISSION_DENIED", message:"Access removed")
        case .deleted: throw SubmissionFailure(status:410, code:"SUBMISSION_DELETED", message:"Deleted")
        case .conflict: throw SubmissionFailure(status:409, code:"IDEMPOTENCY_CONFLICT", message:"Conflict")
        }
    }
}
actor Gate {
    var entered = false
    var entryWaiter: CheckedContinuation<Void,Never>?
    var releaseWaiter: CheckedContinuation<Void,Never>?
    func pause() async {
        entered = true
        entryWaiter?.resume(); entryWaiter = nil
        await withCheckedContinuation { releaseWaiter = $0 }
    }
    func waitForEntry() async {
        if entered { return }
        await withCheckedContinuation { entryWaiter = $0 }
    }
    func release() { releaseWaiter?.resume(); releaseWaiter = nil }
}
struct BlockingTransport: SubmissionTransport {
    let gate: Gate
    func submit(_ pending: PendingSubmission) async throws -> Data {
        await gate.pause()
        return Data("{\"submission_id\":\"\(pending.id)\",\"message_id\":\"00000000-0000-4000-8000-000000000002\",\"submission_status\":\"COMMITTED\",\"accepted_at\":\"2026-12-28T12:00:00Z\"}".utf8)
    }
    func lookup(_ pending: PendingSubmission) async throws -> Data {
        throw SubmissionFailure(status:404,code:"SUBMISSION_UNKNOWN",message:"Unknown")
    }
}
func expectFailure(_ label: String, _ operation: () async throws -> Void) async {
    do { try await operation(); preconditionFailure(label) } catch { }
}
func corruptSavedIdentity(in root: URL, scope: SubmissionScope) throws {
    if let entries = FileManager.default.enumerator(at:root,includingPropertiesForKeys:nil) {
        for case let location as URL in entries where location.pathExtension == "json" {
            let data = try Data(contentsOf:location)
            if let stored = try? JSONDecoder().decode(PendingSubmission.self,from:data), stored.scope == scope {
                var object = try JSONSerialization.jsonObject(with:data) as! [String:Any]
                object["id"] = SubmissionOutbox.uuidV7()
                try JSONSerialization.data(withJSONObject:object).write(to:location,options:.atomic)
            }
        }
    }
}
func runChecks() async throws {
    let root = FileManager.default.temporaryDirectory.appendingPathComponent("cheers-submission-checks-" + UUID().uuidString)
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: root) }
    let scope = SubmissionScope(server:"https://gateway.test/api/v1", account:"account-a", channel:"channel-a")
    let journal = SubmissionOutbox(directory:root)
    for (status, code, editable) in [(409,"BOT_UNAVAILABLE",true), (404,"REPLY_UNAVAILABLE",true),
        (403,"REFERENCE_UNAVAILABLE",true), (403,"PERMISSION_DENIED",false), (404,"NOT_FOUND",false),
        (409,"CONFLICT",false), (413,"UNEXPECTED_RESPONSE",false)] {
        let test = SubmissionScope(server:scope.server, account:scope.account, channel:code)
        let network = Transport(root)
        await network.refuse(SubmissionFailure(status:status, code:code, message:code))
        await expectFailure(code) { _ = try await journal.send(test, request:message(), using:network) }
        let restored = SubmissionOutbox(directory:root)
        let pending = try await restored.pending(test)!
        require((pending.rejection != nil) == editable, code)
        await network.refuse(nil)
        if editable {
            let corrected = try await restored.send(test, request:message("Edited"), using:network)
            require(corrected.submissionID != pending.id, code)
        } else {
            await expectFailure(code) { _ = try await restored.send(test, request:message("Edited"), using:network) }
            require(try await restored.recover(test, using:network)?.submissionID == pending.id, code)
        }
    }
    let transport = Transport(root)
    await transport.configure(lost:true)
    await expectFailure("lost response should stay unresolved") { _ = try await journal.send(scope, request:message(), draftText:"  Original instruction  ", using:transport) }
    let saved = try await journal.pending(scope)!
    require(saved.originalText == "  Original instruction  ", "retain exact draft, not trimmed text")
    require(UUID(uuidString:saved.id) != nil && saved.id.split(separator:"-")[2].first == "7", "UUIDv7 required")
    let restarted = SubmissionOutbox(directory:root)
    let recovered = try await restarted.recover(scope, using:transport)!
    require(recovered.submissionID == saved.id, "recover original identity")
    let firstLog = await transport.snapshot()
    require(firstLog.0 == ["POST", "GET"], "lost commit recovered without another POST")
    try await restarted.acknowledge(scope, id:UUID().uuidString)
    let retained = try await restarted.pending(scope)
    require(retained?.receipt != nil, "commit proof persisted before projection fetch")
    await transport.configure(lookup:.unknown)
    await expectFailure("cached commit must never be resubmitted") { _ = try await restarted.recover(scope, using:transport) }
    let proofLog = await transport.snapshot()
    require(proofLog.0.filter{$0 == "POST"}.count == 1, "missing lookup cannot erase commit proof")
    await transport.configure(lookup:.invalid)
    await expectFailure("a lookup failure cannot reclassify a committed send as rejected") { _ = try await restarted.recover(scope,using:transport) }
    let stillCommitted = try await restarted.pending(scope)!
    require(stillCommitted.receipt != nil && stillCommitted.rejection == nil,"keep commit proof on malformed lookup response")
    await expectFailure("lookup rejection must never permit a changed submission") { _ = try await restarted.send(scope,request:message("Changed after lookup error"),using:transport) }
    try await restarted.acknowledge(scope, id:saved.id)
    require(try await restarted.pending(scope) == nil, "projection acknowledgement clears pending slot")

    await transport.configure(lost:true)
    await expectFailure("lost new send") { _ = try await restarted.send(scope, request:message(), using:transport) }
    let original = try await restarted.pending(scope)!
    try await restarted.acknowledge(scope, id:saved.id)
    require(try await restarted.pending(scope)?.id == original.id, "late acknowledgement preserves later send")
    await expectFailure("stale recovery must not consume later metadata") {
        _ = try await restarted.recover(scope, expectedID:saved.id, using:transport)
    }
    await expectFailure("editing an uncertain send must not replace its UUID") { _ = try await restarted.send(scope, request:message("Changed"), using:transport) }
    await transport.configure(lookup:.denied)
    await expectFailure("access loss blocks retry") { _ = try await restarted.recover(scope, using:transport) }
    require(try await restarted.pending(scope)?.id == original.id, "retain identity on permission failure")
    await transport.configure(lookup:.unknown)
    let replayed = try await restarted.recover(scope, using:transport)!
    require(replayed.submissionID == original.id, "unknown lookup retries original ID")
    let exact = await transport.snapshot()
    require(exact.1.suffix(2).first == exact.1.last, "retry bytes are immutable")
    try await restarted.acknowledge(scope, id:original.id)

    await transport.configure(reject:true)
    await expectFailure("consent rejection") { _ = try await restarted.send(scope, request:message(), using:transport) }
    let refused = try await restarted.pending(scope)!
    require(refused.rejection?.code == "AI_CONSENT_REQUIRED", "retain refused draft and review state")
    let beforeReview = await transport.snapshot().0.count
    await expectFailure("unreviewed restore should not send again") { _ = try await restarted.recover(scope, using:transport) }
    require(await transport.snapshot().0.count == beforeReview, "review precedes network retry")
    await transport.configure(lookup:.unknown)
    let consented = try await restarted.recover(scope, reviewed:true, using:transport)!
    require(consented.submissionID == refused.id, "consent retry preserves payload and ID")
    try await restarted.acknowledge(scope, id:refused.id)

    await transport.configure(lost:true)
    await expectFailure("lost send before deletion") { _ = try await restarted.send(scope, request:message(), using:transport) }
    await transport.configure(lookup:.deleted)
    await expectFailure("deleted receipt") { _ = try await restarted.recover(scope, using:transport) }
    require(try await restarted.pending(scope)?.terminalCode == "SUBMISSION_DELETED", "persist deletion state")
    await expectFailure("deleted key cannot become a fresh send automatically") { _ = try await restarted.send(scope, request:message("New text"), using:transport) }
    try await restarted.dismissTerminal(scope)
    require(try await restarted.pending(scope) == nil, "explicit dismissal enables a reviewed new send")

    await transport.configure(reject:true)
    await expectFailure("refused draft") { _ = try await restarted.send(scope, request:message(), using:transport) }
    let rejectedId = try await restarted.pending(scope)!.id
    await transport.configure()
    let corrected = try await restarted.send(scope, request:message("Corrected explicit send"), using:transport)
    require(corrected.submissionID != rejectedId, "only definitive refusal permits a corrected new ID")
    let other = SubmissionScope(server:scope.server, account:"account-b", channel:scope.channel)
    require(try await restarted.pending(other) == nil, "account isolation")
    let otherServer = SubmissionScope(server:"https://elsewhere.test/api/v1", account:scope.account, channel:scope.channel)
    require(try await restarted.pending(otherServer) == nil, "server isolation")
    let otherChannel = SubmissionScope(server:scope.server, account:scope.account, channel:"channel-b")
    require(try await restarted.pending(otherChannel) == nil, "channel isolation")
    // Independent scopes survive deletion of one account's pending partition.
    let otherReceipt = try await restarted.send(other, request:message(), using:transport)
    try await restarted.eraseAccount(server:scope.server,account:scope.account)
    require(try await restarted.pending(scope) == nil, "account deletion erases its pending data")
    require(try await restarted.pending(other)?.id == otherReceipt.submissionID, "account deletion preserves other accounts")
    await expectFailure("deleted account cannot recreate pending data") { _ = try await restarted.send(scope,request:message(),using:transport) }
    let simultaneous = SubmissionScope(server:scope.server,account:"concurrent",channel:scope.channel)
    let gate = Gate(); let blocking = BlockingTransport(gate:gate)
    let first = Task { try await restarted.send(simultaneous,request:message(),using:blocking) }
    await gate.waitForEntry()
    await expectFailure("concurrent sends must not replace an in-flight slot") { _ = try await restarted.send(simultaneous,request:message(),using:blocking) }
    await gate.release()
    let concurrentReceipt = try await first.value
    try await restarted.acknowledge(simultaneous,id:concurrentReceipt.submissionID)
    let erasing = SubmissionScope(server:scope.server,account:"erase-in-flight",channel:scope.channel)
    let eraseGate = Gate(); let eraseTransport = BlockingTransport(gate:eraseGate)
    let inFlight = Task { try await restarted.send(erasing,request:message(),using:eraseTransport) }
    await eraseGate.waitForEntry()
    try await restarted.eraseAccount(server:erasing.server,account:erasing.account)
    await eraseGate.release()
    await expectFailure("in-flight completion cannot recreate erased account data") { _ = try await inFlight.value }
    require(try await restarted.pending(erasing) == nil, "erased account stays erased")
    let badDirectory = root.appendingPathComponent("not-a-directory")
    try Data("file".utf8).write(to:badDirectory)
    let unusable = SubmissionOutbox(directory:badDirectory)
    let callsBefore = await transport.snapshot().0.count
    await expectFailure("storage failure must block network sending") { _ = try await unusable.send(scope,request:message(),using:transport) }
    require(await transport.snapshot().0.count == callsBefore, "never fall back to memory-only sending")
    try corruptSavedIdentity(in:root,scope:other)
    await expectFailure("inconsistent persisted identities must block recovery") { _ = try await restarted.pending(other) }
    let now = Date(timeIntervalSince1970:1_800_000_000)
    let uuid = SubmissionOutbox.uuidV7(now:now).replacingOccurrences(of:"-", with:"")
    require(UInt64(uuid.prefix(12), radix:16) == 1_800_000_000_000, "UUID timestamp in milliseconds")
    require(["8","9","a","b"].contains(String(uuid[uuid.index(uuid.startIndex, offsetBy:16)])), "RFC 4122 UUID variant")
    let automaticScope = SubmissionScope(server:scope.server, account:"automatic-account", channel:"automatic-recovery")
    await transport.configure(lost:true)
    let automatic = try await restarted.send(automaticScope, request:message(), using:transport, recoveringUncertain: { $0 is URLError })
    require(try await restarted.pending(automaticScope)?.id == automatic.submissionID, "automatic recovery keeps original identity")
    try await restarted.acknowledge(automaticScope, id:automatic.submissionID)
    try await restarted.acknowledge(automaticScope, id:automatic.submissionID)
    print("Submission checks passed: persistence, relaunch recovery, immutable retry, consent, deletion, acknowledgement, isolation and UUIDv7")
}
try await runChecks()
