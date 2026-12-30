import Foundation
import CheersSubmissionCore
import CheersContracts
import SwiftProtobuf

final class State: @unchecked Sendable {
    let lock = NSLock()
    var paths: [String] = []
    var payload: Data?
    var accepted = false
    var loseResponse = true
    var consent = false
    var lastResponse: String?
    func update<T>(_ body: (State) -> T) -> T { lock.lock(); defer {lock.unlock()}; return body(self) }
}
final class Stub: URLProtocol, @unchecked Sendable {
    static let state = State()
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}
    override func startLoading() {
        let path = request.url!.path
        Self.state.update { $0.paths.append((request.httpMethod ?? "") + " " + path) }
        if request.httpMethod == "POST", path.contains("/api/v2/") {
            var bytes = request.httpBody
            if bytes == nil, let stream = request.httpBodyStream {
                stream.open(); defer { stream.close() }
                var result = Data(); var buffer = [UInt8](repeating:0, count:4096)
                while stream.hasBytesAvailable { let count = stream.read(&buffer,maxLength:buffer.count); if count <= 0 {break}; result.append(contentsOf:buffer.prefix(count)) }
                bytes = result
            }
            guard let bytes else { preconditionFailure("missing request bytes") }
            let refusal = Self.state.update { state in state.payload = bytes; return state.consent }
            if refusal {
                respond(428, #"{"error":{"code":"AI_CONSENT_REQUIRED","message":"Review consent","ai_disclosures":[{"bot_id":"00000000-0000-4000-8000-000000000003","bot_name":"Agent","provider_name":"Provider","privacy_url":"https://provider.test/privacy","data_use":"Process prompt","policy_version":"1"}]},"future_optional_field":true}"#)
                return
            }
            let lose = Self.state.update {state in state.accepted=true; let result=state.loseResponse; state.loseResponse=false; return result}
            if lose { client?.urlProtocol(self,didFailWithError:URLError(.networkConnectionLost)); return }
            respond(201, receipt()); return
        }
        if path.contains("/submissions/") {
            if Self.state.update({$0.accepted}) {respond(200,receipt())}
            else {respond(404,#"{"error":{"code":"SUBMISSION_UNKNOWN","message":"Unknown"}}"#)}
            return
        }
        if path.hasSuffix("/messages/00000000-0000-4000-8000-000000000002") {
            respond(200,#"{"v":1,"msg_id":"00000000-0000-4000-8000-000000000002","channel_id":"00000000-0000-4000-8000-000000000001","sender_type":"user","content":"Saved message","channel_seq":1,"context_bundle":{"origin":"human","items":[{"verb":"channel.plan.read","params":{}}],"prompt":"Extra background"}}"#)
            return
        }
        preconditionFailure("unexpected route \(path)")
    }
    func receipt() -> String {
        let data=Self.state.update{$0.payload!}
        let body=try! JSONSerialization.jsonObject(with:data) as! [String:Any]
        return """
        {"submission_id":"\(body["submission_id"]!)","message_id":"00000000-0000-4000-8000-000000000002","submission_status":"COMMITTED","accepted_at":"2026-12-28T12:00:00Z","future_optional_field":true}
        """
    }
    func respond(_ status:Int,_ body:String) {
        Self.state.update { $0.lastResponse = body }
        client?.urlProtocol(self,didReceive:HTTPURLResponse(url:request.url!,statusCode:status,httpVersion:nil,headerFields:["Content-Type":"application/json"])!,cacheStoragePolicy:.notAllowed)
        client?.urlProtocol(self,didLoad:Data(body.utf8));client?.urlProtocolDidFinishLoading(self)
    }
}
func checks() async throws {
    func stage(_ name: String) {
        FileHandle.standardError.write(Data("iOS API fixture: \(name)\n".utf8))
    }
    stage("well-known Timestamp JSON conformance")
    let timestamp = try Google_Protobuf_Timestamp(jsonString: #""2026-12-28T12:00:00Z""#)
    precondition(timestamp.seconds == 1_798_459_200 && timestamp.nanos == 0)
    let folder=FileManager.default.temporaryDirectory.appendingPathComponent("cheers-ios-api-"+UUID().uuidString)
    defer {try? FileManager.default.removeItem(at:folder)}
    let config=URLSessionConfiguration.ephemeral;config.protocolClasses=[Stub.self]
    let outbox=SubmissionOutbox(directory:folder)
    let api=APIClient(baseURL:URL(string:"https://gateway.test/mount/api/v1")!,token:"test-token",
                      session:URLSession(configuration:config),accountId:"account-a",submissionOutbox:outbox)
    let channel="00000000-0000-4000-8000-000000000001"
    stage("lost-response recovery")
    let result: MessageDto
    do {
        result = try await api.sendMessage(channelId:channel,SendMessageRequest(content:"Saved message"))
    } catch {
        // Only this synthetic URLProtocol fixture uses these diagnostics.
        if let pending = try await api.pendingSubmission(channelId: channel) {
            let raw = try await api.lookup(pending)
            FileHandle.standardError.write(Data("synthetic lookup bytes (start=\(raw.startIndex), count=\(raw.count)): \(String(decoding: raw, as: UTF8.self))\n".utf8))
            var options = SwiftProtobuf.JSONDecodingOptions(); options.ignoreUnknownFields = true
            do {
                _ = try CheersChatV2SubmissionReceipt(jsonUTF8Data: raw, options: options)
                FileHandle.standardError.write(Data("direct receipt decoding succeeded\n".utf8))
            } catch {
                FileHandle.standardError.write(Data("direct receipt decoding failed: \(error)\n".utf8))
            }
            for mode in ["owned-bytes", "string"] {
                do {
                    if mode == "owned-bytes" {
                        _ = try CheersChatV2SubmissionReceipt(jsonUTF8Bytes: Array(raw), options: options)
                    } else {
                        _ = try CheersChatV2SubmissionReceipt(jsonString: String(decoding: raw, as: UTF8.self), options: options)
                    }
                    FileHandle.standardError.write(Data("\(mode) receipt decoding succeeded\n".utf8))
                } catch {
                    FileHandle.standardError.write(Data("\(mode) receipt decoding failed: \(error)\n".utf8))
                }
            }
        }
        throw error
    }
    precondition(result.msgId=="00000000-0000-4000-8000-000000000002")
    precondition(result.contextBundle?.items.first?.displayLabel == "Plan" && result.contextBundle?.prompt == "Extra background")
    let paths=Stub.state.update{$0.paths}
    precondition(paths.count==3 && paths[0]=="POST /mount/api/v2/channels/\(channel)/messages")
    precondition(paths[1].contains("GET /mount/api/v2/channels/\(channel)/submissions/"))
    precondition(paths[2]=="GET /mount/api/v1/channels/\(channel)/messages/\(result.msgId)")
    let cleared = try await api.pendingSubmission(channelId:channel)
    precondition(cleared == nil)
    Stub.state.update{$0.paths=[];$0.accepted=false;$0.consent=true;$0.loseResponse=false}
    stage("consent refusal")
    do {_=try await api.sendMessage(channelId:channel,SendMessageRequest(content:"Saved message"));preconditionFailure("expected consent")}
    catch APIError.aiConsentRequired(let values) {precondition(values.count==1 && values[0].providerName=="Provider")}
    let pending=try await api.pendingSubmission(channelId:channel)!
    precondition(pending.rejection?.code=="AI_CONSENT_REQUIRED")
    Stub.state.update{$0.consent=false}
    stage("reviewed consent recovery")
    _=try await api.recoverSubmission(channelId:channel,reviewed:true)
    let resent=Stub.state.update{try! JSONSerialization.jsonObject(with:$0.payload!) as! [String:Any]}
    precondition(resent["submission_id"] as? String==pending.id)
    let reviewedCleared = try await api.pendingSubmission(channelId:channel)
    precondition(reviewedCleared == nil)
    stage("forward and Context mapping")
    let forward=try SendMessageRequest(content:"",forward:ForwardMessageContent(sourceChannelId:channel,messageIds:[result.msgId])).submissionRequest()
    precondition(forward.forward.messageIds==[result.msgId] && forward.forward.sourceChannelID==channel)
    let context=try SendMessageRequest(content:"Read",fileIds:[result.msgId],sessionId:channel,
        contextBundle:ResourceContextBundle(origin:"human",items:[ResourceContextWireItem(verb:"channel.plan.read",params:["channel_id":.string(channel)],label:"Plan",kind:"plan")])).submissionRequest()
    precondition(context.fileIds==[result.msgId] && context.sessionID==channel && context.contextRefs[0].read.verb=="channel.plan.read")
    let exactRange = ResourceContextWireItem(verb:"channel.messages.by-seq",params:["channel_id":.string(channel)],label:"Message",kind:"message",messageSeq:Int64.max)
    let exactJSON = try exactRange.encodedParamsJSON()
    precondition(exactJSON.contains("\"min_seq\":9223372036854775807") && exactJSON.contains("\"max_seq\":9223372036854775807"))
    let exactRequest = try SendMessageRequest(content:"Read",contextBundle:ResourceContextBundle(origin:"human",items:[exactRange])).submissionRequest()
    precondition(exactRequest.contextRefs[0].read.paramsJson == exactJSON)
    precondition(APIClient.normalizeBaseURL("https://name:password@gateway.test")==nil)
    precondition(APIClient.normalizeBaseURL("https://GATEWAY.test:443/") == APIClient.normalizeBaseURL("https://gateway.test/api/v1"))
    print("iOS API checks passed: v2 routing, lost-response receipt lookup, projection reconciliation, consent, forwarding and context mapping")
}
do { try await checks() }
catch {
    FileHandle.standardError.write(Data("iOS API fixture failed: \(error)\n".utf8))
    let diagnostic = Stub.state.update { "paths=\($0.paths); synthetic response=\($0.lastResponse ?? "none")" }
    FileHandle.standardError.write(Data((diagnostic + "\n").utf8))
    exit(1)
}
