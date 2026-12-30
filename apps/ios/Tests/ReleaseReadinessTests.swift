import XCTest
@testable import Cheers

final class ReleaseReadinessTests: XCTestCase {
    func testIPv6ServerURLsRetainAuthorityBrackets() {
        let expected = "https://[fd81:bc26:db45::2]:12345/test/api/v1"
        XCTAssertEqual(APIClient.normalizeBaseURL(expected + "/")?.absoluteString, expected)
        XCTAssertEqual(APIClient.websocketURL(for: URL(string: expected)!)?.absoluteString,
            "wss://[fd81:bc26:db45::2]:12345/ws")
        XCTAssertEqual(APIClient.normalizeBaseURL("http://[::1]:12345")?.absoluteString,
            "http://[::1]:12345/api/v1")
        XCTAssertNil(APIClient.normalizeBaseURL("http://[fd81:bc26:db45::2]:12345"))
    }

    func testNativeAcceptanceTransportRejectsUnpinnedAndNonprivateRoutes() throws {
        let token = String(repeating: "a", count: 64)
        let pin = String(repeating: "b", count: 64)
        let local = try NativeAcceptanceTransport.session(root: URL(string: "http://127.0.0.1:12345")!, certificateSHA256: nil)
        local.invalidateAndCancel()
        let pinned = try NativeAcceptanceTransport.session(root: URL(string: "https://10.1.2.3:12345/\(token)")!, certificateSHA256: pin)
        pinned.invalidateAndCancel()
        for root in ["http://10.1.2.3:12345/\(token)", "https://example.com:12345/\(token)",
                     "https://10.1.2.3:12345", "https://user@10.1.2.3:12345/\(token)",
                     "https://10.1.2.3:12345/\(token)?query=1"] {
            XCTAssertThrowsError(try NativeAcceptanceTransport.session(root: URL(string: root)!, certificateSHA256: pin))
        }
        XCTAssertThrowsError(try NativeAcceptanceTransport.session(root: URL(string: "https://10.1.2.3:12345/\(token)")!, certificateSHA256: nil))
    }

    @MainActor
    func testLateSubmissionReceiptCannotMutateAnotherIdentity() async throws {
        for serverChanged in [false, true] {
            try await assertLateSubmissionIsolation(serverChanged: serverChanged, refused: false)
        }
    }

    @MainActor
    func testLateSubmissionRefusalCannotExposeAnotherIdentitysConsent() async throws {
        for serverChanged in [false, true] {
            try await assertLateSubmissionIsolation(serverChanged: serverChanged, refused: true)
        }
    }

    @MainActor
    private func assertLateSubmissionIsolation(serverChanged: Bool, refused: Bool) async throws {
        let posted = expectation(description: "Original identity reached the HTTP boundary")
        SubmissionIdentityProbeProtocol.prepare { posted.fulfill() }
        let configuration = URLSessionConfiguration.ephemeral
        configuration.protocolClasses = [SubmissionIdentityProbeProtocol.self]
        configuration.timeoutIntervalForRequest = 5
        let session = URLSession(configuration: configuration)
        defer { session.invalidateAndCancel() }
        let account = "identity-probe-" + UUID().uuidString
        let app = AppModel.submissionUITestApp(networkSession: session,
            base: "https://submission-identity.test/api/v1", account: account)
        let api = try XCTUnwrap(app.api)
        let channel = try JSONDecoder().decode(ChannelDto.self, from: Data("""
        {"channel_id":"\(UUID().uuidString)","name":"Identity isolation","type":"private"}
        """.utf8))
        let model = ChatModel(channel: channel)
        model.attach(app)
        defer { model.detach() }
        await model.loadInitial()
        let operation = Task { await model.send(draft: "Original") }
        await fulfillment(of: [posted], timeout: 5)
        let saved = try await api.pendingSubmission(channelId: channel.channelId)
        let id = try XCTUnwrap(saved?.id)
        if serverChanged {
            app.serverURLString = "https://other.submission-identity.test/api/v1"
        } else {
            app.session = UserSession(userId: "another-" + UUID().uuidString,
                displayName: "Another identity", role: "member", username: "other", avatarURL: nil)
        }
        model.composerText = "Current identity draft"
        SubmissionIdentityProbeProtocol.release(id: id, refused: refused)
        let applied = await operation.value
        XCTAssertFalse(applied, "An old identity's response must not be applied")
        XCTAssertEqual(model.composerText, "Current identity draft")
        XCTAssertTrue(model.messages.isEmpty, "An old receipt must not expose another identity's message")
        XCTAssertNil(model.confirmedDraft)
        XCTAssertNil(model.pendingSubmission)
        XCTAssertTrue(model.pendingAIConsent.isEmpty, "An old refusal must not open another identity's consent")
        try await app.submissionOutbox.eraseAccount(server: api.baseURL.absoluteString, account: account)
    }

    func testSubmissionFixtureCancellationIsScopedToRequestInstance() {
        var request = URLRequest(url: URL(string: "https://submission-fixture.test/ai-consent")!)
        request.httpMethod = "POST"
        request.httpBody = Data(#"{"policy_version":"1"}"#.utf8)
        for _ in 0..<1000 {
            autoreleasepool {
                let client = SubmissionFixtureProbeClient()
                let instance = SubmissionFixtureProtocol(request: request, cachedResponse: nil, client: client)
                instance.startLoading()
                XCTAssertEqual(client.completions, 1, "A previous request's cancellation must not suppress a new response")
                instance.stopLoading()
                instance.respond(200, "{}")
                XCTAssertEqual(client.completions, 1, "A cancelled instance must not deliver another response")
            }
        }
    }

    private func timelineBubble(
        _ message: MessageDto, events: [TraceEventDto] = [], depth: Int = 0,
        last: Bool = false, children: Bool = false
    ) -> TimelineBubble {
        TimelineBubble(message: message, traceEvents: events, isOwn: false, showAvatar: true,
                       isLastSibling: last, hasReplyChildren: children, formattedTime: "", depth: depth)
    }

    func testTimelineThreadSpacingTracksRootChildrenAndLastSibling() {
        let message = MessageDto(msgId: "m", channelId: "c", senderType: "user", content: "Hi")
        XCTAssertEqual(timelineBubble(message).trailingGap, Theme.messageGroupGap)
        XCTAssertEqual(timelineBubble(message, children: true).trailingGap, Theme.messageReplyGap)
        XCTAssertEqual(timelineBubble(message, depth: 1).trailingGap, Theme.messageReplyGap)
        let nested = timelineBubble(message, depth: 2, last: true, children: true)
        XCTAssertEqual(nested.trailingGap, Theme.messageGroupGap)
        XCTAssertEqual(nested.indentation, 2 * Theme.space4)
    }

    func testTimelineRecordRequiresBotAndLiveOrPersistedEvidence() {
        var message = MessageDto(msgId: "m", channelId: "c", senderType: "bot", content: "Hi")
        XCTAssertFalse(timelineBubble(message).showsRecord)
        let event = TraceEventDto(id: "e", msgId: "m", kind: "tool", phase: "start", createdAt: "")
        XCTAssertTrue(timelineBubble(message, events: [event]).showsRecord)
        message.isPartial = true
        XCTAssertTrue(timelineBubble(message).showsRecord)
        message.isPartial = false
        message.traceCount = 1
        XCTAssertTrue(timelineBubble(message).showsRecord)
        message.traceCount = 0
        message.traceHasFailure = true
        XCTAssertTrue(timelineBubble(message).showsRecord)
        message.traceHasFailure = false
        let item = ResourceContextWireItem(verb: "read", params: [:], label: "Plan", kind: "plan")
        message.contextBundle = ResourceContextBundle(origin: "chat", items: [item])
        XCTAssertTrue(timelineBubble(message).showsRecord)
        message.contextBundle = ResourceContextBundle(origin: "human", items: [], prompt: "Supplementary prompt")
        XCTAssertTrue(timelineBubble(message).showsRecord)
        message.senderType = "user"
        XCTAssertFalse(timelineBubble(message, events: [event]).showsRecord)
    }

    func testTimelineAnchorsOnlyOnHistoryPrepend() {
        let old = ["load-older", "day-b", "b", "c"]
        func decision(_ new: [String]) -> TimelineScroll {
            TimelineScroll.decide(old: old, new: new, jump: nil, bottom: false)
        }
        XCTAssertEqual(decision(["day-a", "a", "b"]), .preserveAnchor)
        XCTAssertEqual(decision(["c", "d"]), .stay)
        XCTAssertEqual(decision(["x", "y"]), .stay)
        XCTAssertEqual(decision(["c", "b"]), .stay)
        XCTAssertEqual(decision(["b", "c", "d"]), .stay)
        XCTAssertEqual(decision([]), .stay)
        XCTAssertEqual(TimelineScroll.decide(old: [], new: ["b"], jump: nil, bottom: true), .bottom)
        XCTAssertEqual(TimelineScroll.decide(old: old, new: ["a", "b"], jump: "b", bottom: true), .jump("b"))
    }

    func testTimelineResolvesSystemRowsAndFoldedPermissions() {
        let rows: Set<String> = ["sys-p", "m"]
        XCTAssertEqual(TimelineScroll.target(messageID: "p", source: "m", rows: rows), "m")
        XCTAssertEqual(TimelineScroll.target(messageID: "p", source: nil, rows: rows), "sys-p")
        XCTAssertNil(TimelineScroll.target(messageID: "missing", source: nil, rows: rows))
    }

    func testChannelPanelQueuesConsentAndSeparatesFileDestinations() {
        XCTAssertNil(ChannelPanel.presented(nil, needsConsent: false))
        XCTAssertEqual(ChannelPanel.presented(.search, needsConsent: true), .search)
        XCTAssertEqual(ChannelPanel.presented(nil, needsConsent: true), .consent)
        XCTAssertNotEqual(ChannelPanel.workbench(reference: "cheers:inbox/document"), .workbench(reference: nil))
        XCTAssertNotEqual(ChannelPanel.attachments, .workbench(reference: nil))
    }

    func testSendAcknowledgementPreservesDraftEditedWhileWaiting() {
        let receipt = ConfirmedDraft(text: "first")
        var live = "first, updated"
        receipt.apply(to: &live)
        XCTAssertEqual(live, "first, updated")
        live = "first"
        receipt.apply(to: &live)
        XCTAssertEqual(live, "")
        XCTAssertNotEqual(receipt, ConfirmedDraft(text: "first"))
    }

    func testFleetSearchFindsUsernameBehindDisplayName() {
        XCTAssertTrue(FleetSearch.matches("@codex", name: "Helper", username: "Codex", status: nil))
        XCTAssertTrue(FleetSearch.matches("ready", name: "Helper", username: nil, status: "Ready"))
        XCTAssertFalse(FleetSearch.matches("other", name: "Helper", username: "Codex", status: nil))
    }

    func testCompletedTraceFailureOverridesToolSymbol() {
        XCTAssertEqual(
            TraceRecordVisualState.resolve(
                isRunning: false,
                hasFailure: true,
                currentEventSymbol: "terminal"
            ),
            .failure
        )
        XCTAssertEqual(
            TraceRecordVisualState.resolve(
                isRunning: true,
                hasFailure: true,
                currentEventSymbol: "terminal"
            ),
            .event(symbol: "terminal")
        )
    }

    func testGitHubSignInCapabilityAndOptionalProviders() throws {
        let enabled = try JSONDecoder().decode(AuthCapabilities.self,
            from: Data("{\"providers\":{\"github\":true,\"google\":true}}".utf8))
        XCTAssertTrue(enabled.signInWithGitHub)
        XCTAssertTrue(enabled.signInWithGoogle)
        let absent = try JSONDecoder().decode(AuthCapabilities.self, from: Data("{}".utf8))
        XCTAssertFalse(absent.signInWithGitHub)
    }

    func testIdentityConfirmationAndStructuredAuthErrorDecode() throws {
        let flow = try JSONDecoder().decode(IdentityConfirmationFlow.self,
            from: Data("{\"transaction_id\":\"proof\",\"status\":\"method_required\",\"methods\":[\"passkey\",\"email\"]}".utf8))
        XCTAssertEqual(flow.transactionId, "proof")
        XCTAssertEqual(flow.methods, ["passkey", "email"])
        let error = try JSONDecoder().decode(ApiErrorBody.self,
            from: Data("{\"code\":\"account_link_required\",\"message\":\"Sign in first\"}".utf8))
        XCTAssertEqual(error.message, "Sign in first")
    }

    func testArtifactIdentityAndAttachmentAvailability() throws {
        let raw = Data("""
        {"artifact_id":"stable-id","channel_id":"channel","uri":"cheers:artifact/stable-id",
         "title":"Report.pdf","source_kind":"attachment","source_id":"blob-id","path":null,
         "content_type":"application/pdf","size_bytes":123,"version":7,"availability":"ready","expires_at":null}
        """.utf8)
        let artifact = try JSONDecoder().decode(ChannelArtifact.self, from: raw)
        XCTAssertEqual(artifact.contextItem.verb, "channel.artifacts.read")
        XCTAssertEqual(artifact.contextItem.params["artifact_id"], .string("stable-id"))
        XCTAssertEqual(artifact.attachment?.fileId, "blob-id")
        let expired = try JSONDecoder().decode(ChannelArtifact.self,
            from: Data(String(decoding: raw, as: UTF8.self).replacingOccurrences(of: "\"ready\"", with: "\"expired\"").utf8))
        XCTAssertNil(expired.attachment)
        XCTAssertFalse(expired.isReady)
    }

    func testUndeliveredAttachmentsDecodeOnlyOnFinishedBotReplies() throws {
        func message(_ fields: String) throws -> MessageDto {
            try JSONDecoder().decode(MessageDto.self, from: Data("""
            {"msg_id":"m","channel_id":"c","sender_type":"bot","content":"done",\(fields)}
            """.utf8))
        }
        let reply = try message("""
        "content_data":{"attachment_errors":[
          {"filename":"exec-1.png","code":"TOO_LARGE","message":"larger than the 8 MB attachment limit"},
          {"filename":42},"not an object"]}
        """)
        XCTAssertEqual(reply.attachmentErrors, [
            AttachmentDeliveryError(filename: "exec-1.png", code: "TOO_LARGE",
                                    message: "larger than the 8 MB attachment limit"),
            AttachmentDeliveryError(filename: "", code: "", message: ""),
        ])

        var human = reply
        human.senderType = "user"
        XCTAssertTrue(human.attachmentErrors.isEmpty)
        var streaming = reply
        streaming.isPartial = true
        XCTAssertTrue(streaming.attachmentErrors.isEmpty)
        XCTAssertTrue(try message("\"content_data\":{\"attachment_errors\":\"x\"}").attachmentErrors.isEmpty)
    }

    func testArtifactSnapshotUsesCanonicalVersionAndSourceData() throws {
        let content = try JSONDecoder().decode(ChannelArtifactContent.self, from: Data("""
        {"artifact":{"artifact_id":"stable-id","channel_id":"channel","uri":"cheers:artifact/stable-id",
          "title":"Renamed.tsx","source_kind":"text","source_id":"source-id","path":"Renamed.tsx",
          "content_type":null,"size_bytes":12,"version":9,"availability":"ready","expires_at":null},
         "content":"export default function Page() {}","kind":"text","truncated":false}
        """.utf8))
        XCTAssertEqual(content.artifact.version, 9)
        XCTAssertTrue(content.artifact.isInteractive)
        XCTAssertTrue(isChannelArtifactReference(content.artifact.uri))
        XCTAssertFalse(isChannelArtifactReference("cheers://auth/callback"))
    }

    func testWorkbenchExtensionDTOsDecodeScenesAndIgnoreWebRendererDetails() throws {
        let summary = try JSONDecoder().decode(
            WorkbenchExtensionSummary.self,
            from: Data("""
            {"id":"example","version":"1.0.0","title":"Example","description":"",
             "sha256":"abc","origin":"admin",
             "scenes":[{"id":"main","title":"Main","definition":"scenes/main.json"}],
             "renderers":[{"id":"web","title":"Web","entry":"renderers/web.js","match":["**/*.md"]}]}
            """.utf8))

        XCTAssertEqual(summary.scenes.map(\.id), ["main"])
        XCTAssertEqual(summary.renderers.map(\.id), ["web"])
        XCTAssertEqual(inferNativeLens(path: "notes.md", data: nil), "markdown")
    }

    func testWorkbenchSceneItemsDecodePublishedAndNormalizedWireShapes() throws {
        let legacy = try JSONDecoder().decode(
            WorkbenchPanelDef.self,
            from: Data("""
            {"id":"notes","title":"Notes","file":"notes.md","renderer":"builtin:markdown"}
            """.utf8))
        let normalized = try JSONDecoder().decode(
            WorkbenchPanelDef.self,
            from: Data("""
            {"id":"notes","title":"Notes","source":{"kind":"fs","path":"notes.md"},"view":"builtin:markdown"}
            """.utf8))

        XCTAssertEqual(legacy.path, "notes.md")
        XCTAssertEqual(legacy.lensId, "markdown")
        XCTAssertEqual(normalized.path, legacy.path)
        XCTAssertEqual(normalized.lensId, legacy.lensId)
    }

    func testWorkbenchSceneStateDecodesSharedNavigationIndex() {
        let value = JSONValue.object([
            "version": .number(1),
            "order": .array([.string("code"), .string("research")]),
            "titles": .object(["code": .string("Code")]),
            "items": .object(["code": .array([.string("dev/plan.yaml")])]),
        ])

        let state = WorkbenchSceneState(value)

        XCTAssertEqual(state.order, ["code", "research"])
        XCTAssertEqual(state.titles["code"], "Code")
        XCTAssertEqual(state.items["code"], ["dev/plan.yaml"])
    }

    func testGlobalSceneActivationKeepsOnlyNativeRendererBindings() {
        // A scene's items are panels: one `source` and one `view`, where the old shape
        // carried a `file` plus a `lens`/`renderer` pair that could disagree with itself.
        let manifest = WorkbenchTemplateManifest(
            id: "extension:example:main",
            title: "Research",
            items: [
                WorkbenchPanelDef(
                    id: "notes", title: "Notes",
                    source: WorkbenchPanelSource(kind: "fs", path: "notes.md"),
                    view: "builtin:markdown", config: nil),
                WorkbenchPanelDef(
                    id: "web", title: "Web",
                    source: WorkbenchPanelSource(kind: "fs", path: "custom.data"),
                    view: "personal:web", config: nil),
            ],
            seed: nil,
            pin: ["notes.md"])

        let config = workbenchConfiguration(applying: manifest, to: [:])
        let state = WorkbenchSceneState(config["scene_state"])
        let bindings = config["bindings"]?.objectValue

        XCTAssertEqual(state.order, ["extension:example:main"])
        XCTAssertEqual(state.items[manifest.id], ["notes.md", "custom.data"])
        XCTAssertEqual(bindings?["notes.md"], .string("builtin:markdown"))
        XCTAssertNil(bindings?["custom.data"])
        XCTAssertNil(inferNativeLens(path: "custom.data", data: nil))
    }

    func testWorkbenchNativeRendererMatchingUsesParsedData() {
        XCTAssertEqual(inferNativeLens(path: "notes.md", data: nil), "markdown")
        XCTAssertEqual(inferNativeLens(path: "rows.yaml", data: .array([
            .object(["name": .string("A")]),
        ])), "table")
        XCTAssertEqual(inferNativeLens(path: "metrics.yaml", data: .object([
            "series": .array([]),
        ])), "chart")
        XCTAssertEqual(inferNativeLens(path: "codemap/map.yaml", data: .object([
            "codemap": .number(1),
            "nodes": .object([:]),
        ])), "codemap")
        XCTAssertNil(inferNativeLens(path: "config.toml", data: nil))
    }

    func testCodemapParserPreservesGraphAndFocusState() throws {
        let document = try XCTUnwrap(parseCodemap(.object([
            "codemap": .number(1),
            "repo": .string("haowei2000/Cheers"),
            "focus": .array([.string("gateway.fs")]),
            "nodes": .object([
                "gateway.fs": .object([
                    "kind": .string("module"),
                    "label": .string("Filesystem resources"),
                    "summary": .string("Reads and patches Workbench files"),
                    "status": .string("explored"),
                ]),
                "ios": .object([
                    "kind": .string("area"),
                    "label": .string("iOS"),
                    "status": .string("partial"),
                ]),
            ]),
            "edges": .array([.object([
                "from": .string("ios"),
                "to": .string("gateway.fs"),
                "kind": .string("calls"),
            ])]),
        ])))

        XCTAssertEqual(document.repository, "haowei2000/Cheers")
        XCTAssertEqual(document.nodes.map(\.id), ["ios", "gateway.fs"])
        XCTAssertEqual(document.focus, ["gateway.fs"])
        XCTAssertEqual(document.edges, [CodemapEdge(from: "ios", to: "gateway.fs", kind: "calls", label: nil)])
    }

    func testWorkbenchOtherSceneHidesUnsupportedAndConfigFiles() {
        let paths = workbenchOtherPaths(
            discovered: ["notes.md": "markdown", "tasks.yaml": "table", ".workbench.json": "raw"],
            claimed: ["tasks.yaml"],
            existing: ["notes.md", "tasks.yaml", ".workbench.json", "secret.bin"]
        )

        XCTAssertEqual(paths, ["notes.md"])
    }

    func testPasswordChangeReissuesANativeSession() throws {
        // POST /auth/change-password answers with the login contract so the
        // caller can adopt the reissued refresh token.
        let response = try JSONDecoder().decode(LoginResponse.self, from: Data("""
        {"status":"authenticated","requires_2fa":false,"access_token":"a2",
         "refresh_token":"r2","expires_in":600,"token_type":"bearer",
         "user_id":"u1","username":"ada","role":"member"}
        """.utf8))
        XCTAssertFalse(response.needsFactor)
        XCTAssertEqual(response.accessToken, "a2")
        XCTAssertEqual(response.refreshToken, "r2")
        XCTAssertEqual(response.userId, "u1")
    }

    func testProductionServerIdentity() {
        let identity = ServerIdentity.resolve("https://www.tocheers.com/api/v1")

        XCTAssertEqual(identity.kind, .production)
        XCTAssertEqual(identity.title, "Cheers Cloud")
        XCTAssertTrue(identity.isProduction)
    }

    func testCustomServerIdentityExposesHost() {
        let identity = ServerIdentity.resolve("http://localhost:30080/api/v1")

        XCTAssertEqual(identity.kind, .custom)
        XCTAssertEqual(identity.title, "Custom workspace")
        XCTAssertEqual(identity.detail, "localhost")
        XCTAssertFalse(identity.isProduction)
    }

    func testDMUsesPeerNameInsteadOfGenericChannelName() throws {
        let data = Data("""
        {
          "channel_id":"dm-1",
          "workspace_id":null,
          "name":"Direct Message",
          "type":"dm",
          "peer_name":"Ada Lovelace"
        }
        """.utf8)

        let channel = try JSONDecoder().decode(ChannelDto.self, from: data)

        XCTAssertEqual(channel.displayName, "Ada Lovelace")
    }

    func testDMWithoutPeerNeverShowsGenericDirectMessageLabel() throws {
        let data = Data("""
        {
          "channel_id":"dm-2",
          "workspace_id":null,
          "name":"Direct Message",
          "type":"dm"
        }
        """.utf8)

        let channel = try JSONDecoder().decode(ChannelDto.self, from: data)

        XCTAssertEqual(channel.displayName, "Unknown participant")
    }

    func testActivityNotificationDecodesAllBotApprovalFields() throws {
        let data = Data("""
        {
          "id":"bot-channel:channel-1:bot-1",
          "kind":"bot_channel_invite",
          "title":"private-planning",
          "actor_id":"user-1",
          "actor_name":"Ada",
          "created_at":"2026-08-08T00:00:00Z",
          "workspace_id":"workspace-1",
          "channel_id":"channel-1",
          "bot_id":"bot-1",
          "bot_name":"Planner",
          "role":"member",
          "requested_cwd":"/repo",
          "requested_additional_dirs":["/docs"]
        }
        """.utf8)

        let notification = try JSONDecoder().decode(NotificationDto.self, from: data)

        XCTAssertEqual(notification.id, "bot-channel:channel-1:bot-1")
        XCTAssertEqual(notification.botName, "Planner")
        XCTAssertEqual(notification.requestedCwd, "/repo")
        XCTAssertEqual(notification.requestedAdditionalDirs, ["/docs"])
    }

    func testActivityPushRoutesWithoutAChannelId() {
        let destination = PushRouter.destination(from: [
            "type": "activity",
            "notification_id": "friend:request-1",
        ])

        XCTAssertEqual(destination, .activity)
    }

    @MainActor
    func testRealtimeNotificationOnlyTreatsDmKindAsDirectMessage() {
        let dm = Data("""
        {"type":"notification","data":{"kind":"dm","channel_id":"dm-1"}}
        """.utf8)
        let mention = Data("""
        {"type":"notification","data":{"kind":"mention","channel_id":"channel-1"}}
        """.utf8)

        XCTAssertEqual(ChatSocket.directMessageChannelId(fromNotificationFrame: dm), "dm-1")
        XCTAssertNil(ChatSocket.directMessageChannelId(fromNotificationFrame: mention))
    }

    func testApprovalUsesClaudeRawInputAndLocations() throws {
        let request = try permissionRequest("""
        {
          "request_id":"permission-1",
          "title":"ACP permission request",
          "tool": {
            "kind":"edit",
            "title":"Edit release metadata",
            "raw_input":{"file_path":"/repo/Info.plist","content":"1.0.0"},
            "locations":[{"path":"/repo/Info.plist"}]
          },
          "options":[{"option_id":"allow_once","kind":"allow_once"}]
        }
        """)

        XCTAssertEqual(request.title, "Edit release metadata")
        XCTAssertEqual(request.command, "/repo/Info.plist  (5 chars)")
        XCTAssertEqual(request.locations, ["/repo/Info.plist"])
    }

    func testApprovalUsesCursorLocationsWhenCommandIsMissing() throws {
        let request = try permissionRequest("""
        {
          "request_id":"permission-2",
          "tool": {
            "kind":"edit",
            "locations":[{"path":"/repo/Sources/App.swift"}]
          }
        }
        """)

        XCTAssertEqual(request.title, "Approval needed")
        XCTAssertEqual(request.command, "/repo/Sources/App.swift")
        XCTAssertEqual(request.locations, ["/repo/Sources/App.swift"])
    }

    func testApprovalUsesCodexArgvPreview() throws {
        let request = try permissionRequest("""
        {
          "request_id":"permission-3",
          "tool":{"raw_input":{"argv":["xcodebuild","test"]}}
        }
        """)

        XCTAssertEqual(request.command, "xcodebuild test")
    }

    func testAttachmentUploadPolicyRejectsEmptyAndOversizedFiles() {
        XCTAssertThrowsError(try AttachmentUploadPolicy.validate(byteCount: 0)) { error in
            XCTAssertEqual(error as? AttachmentUploadError, .empty)
        }
        XCTAssertNoThrow(try AttachmentUploadPolicy.validate(
            byteCount: AttachmentUploadPolicy.maximumByteCount
        ))
        XCTAssertThrowsError(try AttachmentUploadPolicy.validate(
            byteCount: AttachmentUploadPolicy.maximumByteCount + 1
        ))
    }

    func testImageAttachmentDetectionUsesMimeTypeAndSafeExtensionFallback() throws {
        let mimeImage = try fileRef(filename: "opaque.bin", contentType: "image/webp")
        let extensionImage = try fileRef(filename: "photo.HEIC", contentType: nil)
        let document = try fileRef(filename: "report.pdf", contentType: "application/pdf")

        XCTAssertTrue(mimeImage.isImageAttachment)
        XCTAssertTrue(extensionImage.isImageAttachment)
        XCTAssertFalse(document.isImageAttachment)
    }

    func testTraceEventNormalizesLegacyLivePayload() throws {
        let event = try traceEvent("""
        {
          "event_id":"call-1",
          "msg_id":"message-1",
          "phase":"tool_call_update",
          "status":"completed",
          "data":{"tool_call_id":"call-1"}
        }
        """)

        XCTAssertEqual(event.v, TraceEventContract.version)
        XCTAssertEqual(event.id, "call-1")
        XCTAssertEqual(event.toolCallId, "call-1")
        XCTAssertEqual(event.operationKind, "tool")
        XCTAssertEqual(event.operationId, "call-1")
        XCTAssertTrue(event.isTerminal)
    }

    func testTraceEventNormalizesCrossAgentStatusVocabulary() throws {
        let event = try traceEvent("""
        {
          "msg_id":"message-1",
          "phase":"tool_call_update",
          "status":"done",
          "tool_call_id":"call-1"
        }
        """)

        XCTAssertEqual(event.status, "completed")
        XCTAssertTrue(event.isTerminal)
    }

    func testTraceLifecycleCoalescingPreservesOpeningDetail() throws {
        let opening = try traceEvent("""
        {
          "v":1,
          "id":"row-1",
          "msg_id":"message-1",
          "trace_seq":1,
          "kind":"trace",
          "phase":"tool_call",
          "status":"in_progress",
          "title":"Write novel.txt",
          "data":{
            "tool_call_id":"call-1",
            "input":{"path":"novel.txt","content":"draft"}
          },
          "created_at":"2026-08-02T09:00:00Z"
        }
        """)
        let terminal = try traceEvent("""
        {
          "v":1,
          "id":"call-1",
          "msg_id":"message-1",
          "kind":"trace",
          "phase":"tool_call_update",
          "status":"completed",
          "data":{
            "tool_call_id":"call-1",
            "input":null,
            "output":{"bytes":5}
          },
          "created_at":"2026-08-02T09:00:01Z"
        }
        """)

        let merged = try XCTUnwrap(TraceEventContract.coalesce([opening], [terminal]).first)
        XCTAssertEqual(merged.id, "row-1")
        XCTAssertEqual(merged.traceSeq, 1)
        XCTAssertEqual(merged.title, "Write novel.txt")
        XCTAssertEqual(merged.status, "completed")
        XCTAssertTrue(merged.isTerminal)
        XCTAssertEqual(merged.data?["input"]?["path"]?.stringValue, "novel.txt")
        XCTAssertEqual(merged.data?["output"]?["bytes"]?.numberValue, 5)
    }

    func testTraceCoalescingDeduplicatesSameTransportRow() throws {
        let event = try traceEvent("""
        {
          "id":"plan-1",
          "msg_id":"message-1",
          "trace_seq":2,
          "phase":"plan",
          "status":"completed",
          "created_at":"2026-08-02T09:00:00Z"
        }
        """)

        XCTAssertEqual(TraceEventContract.coalesce([event], [event]).count, 1)
    }

    func testTraceTerminalOperationCannotReopenFromStaleFrame() throws {
        let terminal = try traceEvent("""
        {
          "id":"call-1",
          "msg_id":"message-1",
          "phase":"tool_call_update",
          "status":"completed",
          "data":{"tool_call_id":"call-1"},
          "created_at":"2026-08-02T09:00:01Z"
        }
        """)
        let stale = try traceEvent("""
        {
          "id":"call-1",
          "msg_id":"message-1",
          "phase":"tool_call_update",
          "status":"in_progress",
          "data":{"tool_call_id":"call-1"},
          "created_at":"2026-08-02T09:00:00Z"
        }
        """)

        let merged = try XCTUnwrap(TraceEventContract.coalesce([terminal], [stale]).first)
        XCTAssertTrue(merged.isTerminal)
        XCTAssertEqual(merged.status, "completed")
    }

    func testTraceCoalescingDropsTransientThoughtChunks() throws {
        let finished = try traceEvent("""
        {
          "id":"finished-1",
          "msg_id":"message-1",
          "trace_seq":3,
          "phase":"prompt_finished",
          "status":"completed",
          "created_at":"2026-08-02T09:00:02Z"
        }
        """)
        let thought = try traceEvent("""
        {
          "id":"thought-1",
          "msg_id":"message-1",
          "producer_seq":2,
          "phase":"agent_thought_chunk",
          "status":"running",
          "created_at":"2026-08-02T09:00:01Z"
        }
        """)

        let events = TraceEventContract.coalesce([finished], [thought])
        XCTAssertEqual(events.map(\.id), ["finished-1"])
    }

    func testToolPresentationAcceptsOnlyGatewayV2EventTypes() throws {
        let event = try traceEvent("""
        {
          "msg_id":"message-1",
          "phase":"tool_call_update",
          "status":"completed",
          "data":{
            "presentation":{
              "v":2,
              "event_type":"git_status",
              "family":"git",
              "operation":"status",
              "command":"git status --short --branch",
              "cwd":"/repo/Cheers"
            }
          }
        }
        """)

        XCTAssertEqual(event.toolPresentation?.eventType, .gitStatus)
        XCTAssertEqual(event.toolPresentation?.command, "git status --short --branch")
        XCTAssertEqual(event.toolPresentation?.cwd, "/repo/Cheers")
    }

    func testToolPresentationRejectsLegacyAndUnknownEventTypes() throws {
        let legacy = try JSONDecoder().decode(JSONValue.self, from: Data("""
        {"v":1,"renderer":"git_status","family":"git","operation":"status"}
        """.utf8))
        let unknown = try JSONDecoder().decode(JSONValue.self, from: Data("""
        {"v":2,"event_type":"mystery_tool","family":"git","operation":"status"}
        """.utf8))

        XCTAssertNil(ToolPresentation.parse(legacy))
        XCTAssertNil(ToolPresentation.parse(unknown))
    }

    func testGitStatusResultUsesStructuredGatewayPayload() throws {
        let event = try traceEvent("""
        {
          "msg_id":"message-1",
          "phase":"tool_call_update",
          "status":"completed",
          "data":{
            "presentation":{
              "v":2,
              "event_type":"git_status",
              "family":"git",
              "operation":"status",
              "result":{
                "kind":"git_status",
                "branch":"feature/tool-presentation",
                "clean":false,
                "counts":{"staged":1,"unstaged":2,"untracked":1,"conflicted":0},
                "files":[
                  {"path":"apps/ios/Sources/Views/BotTracePanelView.swift","index":" ","worktree":"M","state":"unstaged"}
                ],
                "truncated":false
              }
            }
          }
        }
        """)

        let result = try XCTUnwrap(GitStatusResult.parse(event.toolPresentation))
        XCTAssertEqual(result.branch, "feature/tool-presentation")
        XCTAssertEqual(result.counts.unstaged, 2)
        XCTAssertEqual(result.files.first?.state, .unstaged)
    }

    func testMessageTreeNestsRepliesUnderParent() {
        let root = MessageDto(
            msgId: "root", channelId: "c1", channelSeq: 1,
            senderType: "user", senderId: "u1", content: "hi"
        )
        let bot = MessageDto(
            msgId: "bot1", channelId: "c1", channelSeq: 2,
            senderType: "bot", senderId: "b1", content: "ok",
            replyToMsgId: "root",
            contentData: .object(["session_id": .string("sid-1")])
        )
        let reply = MessageDto(
            msgId: "r1", channelId: "c1", channelSeq: 3,
            senderType: "user", senderId: "u1", content: "more",
            replyToMsgId: "bot1"
        )
        let grouped = MessageTree.groupByReply([root, bot, reply])
        XCTAssertEqual(grouped.roots.map(\.msgId), ["root"])
        XCTAssertEqual(grouped.childrenByParent["root"]?.map(\.msgId), ["bot1"])
        XCTAssertEqual(grouped.childrenByParent["bot1"]?.map(\.msgId), ["r1"])
        XCTAssertEqual(MessageTree.messageSessionId(bot), "sid-1")
    }

    func testMessageTreeKeepsOrphanRepliesAsRoots() {
        let orphan = MessageDto(
            msgId: "o1", channelId: "c1", channelSeq: 1,
            senderType: "user", senderId: "u1", content: "x",
            replyToMsgId: "missing"
        )
        let grouped = MessageTree.groupByReply([orphan])
        XCTAssertEqual(grouped.roots.map(\.msgId), ["o1"])
    }

    func testMessageTreeFoldsAnchoredPermissions() {
        let bot = MessageDto(
            msgId: "bot1", channelId: "c1", channelSeq: 1,
            senderType: "bot", senderId: "b1", content: "ok"
        )
        let perm = MessageDto(
            msgId: "p1", channelId: "c1", channelSeq: 2,
            senderType: "bot", senderId: "b1", content: "",
            msgType: "permission",
            contentData: .object([
                "source_msg_id": .string("bot1"),
                "request_id": .string("req1"),
            ])
        )
        let grouped = MessageTree.groupByReply([bot, perm])
        XCTAssertEqual(grouped.roots.map(\.msgId), ["bot1"])
        XCTAssertNil(grouped.byId["p1"])
        XCTAssertEqual(MessageTree.permissionSourceId(perm), "bot1")
    }

    @MainActor
    func testTaskClaimEventRequiresMatchingEnvelopeChannel() throws {
        let event = Data("""
        {"type":"task_claim_updated","channel_id":"c1","data":{
          "claim_id":"claim1","channel_id":"c1","status":"cancelled","execution_msg_id":null,
          "confirmation_message":{"msg_id":"confirmation1","content_data":{
            "claim_id":"claim1","claim_status":"cancelled","claim_revision":3,"resolved":true}},
          "future_field":true}}
        """.utf8)
        let update = try XCTUnwrap(ChatSocket.taskClaimUpdate(from: event))
        XCTAssertEqual(update.status, "cancelled")
        let wrongChannel = Data(String(decoding: event, as: UTF8.self)
            .replacingOccurrences(of: "\"channel_id\":\"c1\",\"data\"", with: "\"channel_id\":\"c2\",\"data\"").utf8)
        XCTAssertNil(ChatSocket.taskClaimUpdate(from: wrongChannel))
    }

    func testScheduledMessageDecodesAndResumesAnIntervalFromNow() throws {
        let task = try JSONDecoder().decode(ScheduledMessageDto.self, from: Data("""
        {"id":"t1","title":"Standup","channelId":"c1","channelName":"team","content":"Hi",
         "mentionIds":["b1"],"schedule":{"kind":"interval","everyMinutes":60},
         "nextRunAt":null,"enabled":false,"sourceExtensionId":null,"sourceAutomationId":null,
         "lastRunAt":null,"lastError":null,"consecutiveFailures":0,"retryAttempt":0,
         "createdAt":"2026-11-04T08:00:00Z","updatedAt":"2026-11-04T08:00:00Z"}
        """.utf8))
        XCTAssertEqual(task.statusLabel, "Paused")
        let now = Date(timeIntervalSince1970: 1_800_000_000)
        let resumed = task.input(enabled: true, now: now)
        XCTAssertTrue(resumed.enabled)
        let startAt = try XCTUnwrap(resumed.schedule.startAt.flatMap(TimeFormat.parse))
        XCTAssertEqual(startAt, now.addingTimeInterval(3600))
        XCTAssertNil(task.input(enabled: false).schedule.startAt)
    }

    func testSuggestedQuestionsMatchTheWebValidation() throws {
        let value = try JSONDecoder().decode(JSONValue.self, from: Data("""
        [{"text":"Ask {{mention:who}} about it","slots":[{"key":"who","kind":"mention"}]},
         {"text":"Plain follow-up"},
         {"text":"Undeclared {{file:x}}"},
         {"text":"Broken {{oops}}"}]
        """.utf8))
        let questions = SuggestedQuestion.parse(value)
        XCTAssertEqual(questions.map(\.displayText), ["Ask [mention] about it", "Plain follow-up"])
    }

    func testSuggestionsOnlyFollowTheCurrentUsersOwnTurn() {
        func message(_ id: String, _ type: String, _ sender: String, suggestions: Bool = false) -> MessageDto {
            MessageDto(
                msgId: id, channelId: "c1", senderType: type, senderId: sender, content: "x",
                contentData: suggestions
                    ? .object(["suggested_questions": .array([.object(["text": .string("Next?")])])])
                    : nil
            )
        }
        let mine = message("u1", "user", "me")
        let theirs = message("u2", "user", "someone")
        let reply = message("b1", "bot", "bot", suggestions: true)
        XCTAssertEqual(SuggestedQuestion.active(in: [mine, reply], currentUserId: "me")?.msgId, "b1")
        XCTAssertNil(SuggestedQuestion.active(in: [theirs, reply], currentUserId: "me"))
        XCTAssertNil(SuggestedQuestion.active(in: [mine, reply, mine], currentUserId: "me"))
    }

    func testElicitationFormParsesFieldsAndRequiredValues() throws {
        let data = try JSONDecoder().decode(JSONValue.self, from: Data("""
        {"request_id":"e1","mode":"form","message":"Pick a target","initiating_user_id":"u1",
         "requested_schema":{"type":"object","required":["env","notes"],"properties":{
           "env":{"type":"string","title":"Environment","oneOf":[{"const":"prod","title":"Production"},{"const":"dev"}]},
           "notes":{"type":"string"},
           "count":{"type":"integer","default":3},
           "tags":{"type":"array","items":{"enum":["a","b"]}}}}}
        """.utf8))
        let request = try XCTUnwrap(ElicitationRequest(contentData: data))
        XCTAssertEqual(request.fields.map(\.name), ["count", "env", "notes", "tags"])
        let env = try XCTUnwrap(request.fields.first { $0.name == "env" })
        XCTAssertEqual(env.choices?.map(\.title), ["Production", "dev"])
        XCTAssertEqual(env.choices?.first?.value, .string("prod"))
        XCTAssertEqual(request.fields.first { $0.name == "tags" }?.choices?.count, 2)
        XCTAssertEqual(request.fields.first { $0.name == "count" }?.defaultValue, .number(3))

        XCTAssertEqual(request.missingRequiredField(in: ["env": .string("prod")])?.name, "notes")
        XCTAssertNil(request.missingRequiredField(in: ["env": .string("prod"), "notes": .string("ok")]))
        XCTAssertTrue(request.canRespond(userId: "u1"))
        XCTAssertFalse(request.canRespond(userId: "u2"))
    }

    @MainActor
    func testResourceErrorFrameCarriesServerCodeAndMessage() throws {
        let failed = Data("""
        {"type":"resource_res","v":1,"req_id":"r1","ok":false,
         "error":{"code":"VERSION_CONFLICT","message":"Plan changed"}}
        """.utf8)
        let response = try XCTUnwrap(ChatSocket.resourceResponse(from: failed))
        XCTAssertEqual(response.reqId, "r1")
        guard case .failure(.server(let code, let message)) = response.result else {
            return XCTFail("expected a server error, got \(response.result)")
        }
        XCTAssertEqual(code, "VERSION_CONFLICT")
        XCTAssertEqual(message, "Plan changed")

        let ok = Data(#"{"type":"resource_res","v":1,"req_id":"r2","ok":true,"data":{"n":1}}"#.utf8)
        let success = try XCTUnwrap(ChatSocket.resourceResponse(from: ok))
        guard case .success = success.result else { return XCTFail("expected success") }
    }

    func testTaskClaimHttpAndSocketProjectionsCannotDowngradeEachOther() {
        let pending = claimConfirmation(status: "pending", revision: 1)
        let cancelled = TaskClaimUpdate(
            claimId: "claim1", channelId: "c1", status: "cancelled", executionMsgId: nil,
            confirmationMessage: .init(msgId: pending.msgId, contentData: claimData(status: "cancelled", revision: 3))
        )
        let lateApproval = TaskClaimUpdate(
            claimId: "claim1", channelId: "c1", status: "executing", executionMsgId: "execution1",
            confirmationMessage: .init(msgId: pending.msgId, contentData: claimData(status: "executing", revision: 2))
        )
        let current = TaskClaimProjection.applying(cancelled, to: pending)
        XCTAssertEqual(current.contentData?["claim_status"]?.stringValue, "cancelled")
        XCTAssertEqual(current.content, pending.content)
        XCTAssertEqual(current.channelSeq, pending.channelSeq)
        XCTAssertEqual(TaskClaimProjection.applying(lateApproval, to: current), current)
        XCTAssertEqual(TaskClaimProjection.applying(cancelled, to: current), current)
        XCTAssertEqual(TaskClaimProjection.preservingNewerMetadata(in: pending, previous: current), current)
    }

    func testTaskClaimProjectionRejectsUnrelatedMessagesAndMalformedRevisions() {
        let pending = claimConfirmation(status: "pending", revision: 1)
        func update(channel: String = "c1", claim: String = "claim1", message: String = "confirmation1", revision: Double = 2) -> TaskClaimUpdate {
            .init(claimId: claim, channelId: channel, status: "failed", executionMsgId: nil,
                  confirmationMessage: .init(msgId: message, contentData: claimData(status: "failed", revision: revision)))
        }
        for invalid in [update(channel: "c2"), update(claim: "other"), update(message: "source1"), update(revision: 0), update(revision: 1.5)] {
            XCTAssertEqual(TaskClaimProjection.applying(invalid, to: pending), pending)
        }
        var other = pending
        other.msgType = "normal"
        XCTAssertEqual(TaskClaimProjection.applying(update(), to: other), other)
        other = pending
        other.isDeleted = true
        XCTAssertEqual(TaskClaimProjection.applying(update(), to: other), other)
    }

    func testTaskClaimWarmCacheRevalidationPreservesNewerProjection() {
        var legacy = claimConfirmation(status: "pending", revision: 1)
        legacy.contentData = .object(["claim_id": .string("claim1"), "resolved": .bool(false)])
        XCTAssertTrue(TaskClaimProjection.needsRevalidation(legacy))
        let executing = claimConfirmation(status: "executing", revision: 2)
        XCTAssertTrue(TaskClaimProjection.needsRevalidation(executing))
        let completed = claimConfirmation(status: "completed", revision: 3)
        XCTAssertFalse(TaskClaimProjection.needsRevalidation(completed))
        XCTAssertEqual(TaskClaimProjection.applyingSnapshot(completed, to: legacy).contentData, completed.contentData)
        XCTAssertEqual(TaskClaimProjection.applyingSnapshot(executing, to: completed), completed)
        var unrelated = completed
        unrelated.msgId = "another-message"
        XCTAssertEqual(TaskClaimProjection.applyingSnapshot(unrelated, to: legacy), legacy)
        var legacyClosed = legacy
        legacyClosed.contentData = .object(["claim_id": .string("claim1"), "resolved": .bool(true)])
        XCTAssertEqual(TaskClaimProjection.applyingSnapshot(legacy, to: legacyClosed), legacyClosed)
        var equalRevisionPending = completed
        equalRevisionPending.contentData = claimData(status: "pending", revision: 3)
        XCTAssertEqual(TaskClaimProjection.applyingSnapshot(equalRevisionPending, to: completed), completed)
        XCTAssertNil(TaskClaimProjection.revision(claimData(status: "pending", revision: 9_007_199_254_740_992)))
    }

    func testDiscussionMergePreservesNewerTaskClaimMetadata() {
        let root = MessageDto(msgId: "root", channelId: "c1", channelSeq: 1,
                              senderType: "user", senderId: "u1", content: "Task")
        var stale = claimConfirmation(status: "executing", revision: 2)
        stale.replyToMsgId = root.msgId
        var completed = claimConfirmation(status: "completed", revision: 3)
        completed.replyToMsgId = root.msgId
        let merged = MessageTree.mergeDiscussion(root: root, replies: [completed], live: [stale])
        XCTAssertEqual(merged.first { $0.msgId == completed.msgId }?.contentData, completed.contentData)
    }

    func testTaskClaimRevalidationAppliesOnlyMatchingExplicitTombstones() {
        let pending = claimConfirmation(status: "pending", revision: 1)
        var tombstone = pending
        tombstone.isDeleted = true
        let deleted = TaskClaimProjection.applyingSnapshot(tombstone, to: pending)
        XCTAssertEqual(deleted.isDeleted, true)
        XCTAssertTrue(deleted.content.isEmpty)
        XCTAssertFalse(TaskClaimProjection.needsRevalidation(deleted))
        XCTAssertEqual(TaskClaimProjection.preservingNewerMetadata(in: pending, previous: deleted), deleted)

        let completed = claimConfirmation(status: "completed", revision: 3)
        let newerDeleted = TaskClaimProjection.applyingSnapshot(tombstone, to: completed)
        XCTAssertEqual(newerDeleted.isDeleted, true)
        XCTAssertEqual(newerDeleted.contentData, completed.contentData)
        for keyPath in [\MessageDto.msgId, \MessageDto.channelId] {
            var unrelated = tombstone
            unrelated[keyPath: keyPath] = "another-id"
            XCTAssertEqual(TaskClaimProjection.applyingSnapshot(unrelated, to: pending), pending)
        }
        var unrelated = tombstone
        unrelated.senderId = "another-bot"
        XCTAssertEqual(TaskClaimProjection.applyingSnapshot(unrelated, to: pending), pending)
        unrelated = tombstone
        unrelated.contentData = .object(["claim_id": .string("another-claim")])
        XCTAssertEqual(TaskClaimProjection.applyingSnapshot(unrelated, to: pending), pending)
    }

    func testTaskClaimActionsRequirePendingOrLegacyUnresolvedState() {
        let pending = claimConfirmation(status: "pending", revision: 1)
        XCTAssertTrue(TaskClaimProjection.isUnresolved(pending))
        var legacy = pending
        legacy.contentData = .object(["claim_id": .string("claim1"), "resolved": .bool(false)])
        XCTAssertTrue(TaskClaimProjection.isUnresolved(legacy))
        for status in ["executing", "completed", "failed", "cancelled", "rejected", "unknown"] {
            var inconsistent = claimConfirmation(status: status, revision: 2)
            var fields = inconsistent.contentData!.objectValue!
            fields["resolved"] = .bool(false)
            inconsistent.contentData = .object(fields)
            XCTAssertFalse(TaskClaimProjection.isUnresolved(inconsistent))
        }
        legacy.isDeleted = true
        XCTAssertFalse(TaskClaimProjection.isUnresolved(legacy))
    }

    private func claimData(status: String, revision: Double) -> JSONValue {
        .object(["claim_id": .string("claim1"), "requester_id": .string("u1"),
                 "claim_status": .string(status), "claim_revision": .number(revision),
                 "resolved": .bool(status != "pending")])
    }

    private func claimConfirmation(status: String, revision: Double) -> MessageDto {
        MessageDto(msgId: "confirmation1", channelId: "c1", channelSeq: 2,
                   senderType: "bot", senderId: "b1", content: "Claim request",
                   msgType: "task_claim_confirmation", isPartial: false,
                   contentData: claimData(status: status, revision: revision))
    }

    private func permissionRequest(_ json: String) throws -> PermissionRequest {
        let value = try JSONDecoder().decode(JSONValue.self, from: Data(json.utf8))
        return try XCTUnwrap(PermissionRequest(contentData: value))
    }

    private func fileRef(filename: String, contentType: String?) throws -> MessageFileRef {
        var object: [String: Any] = [
            "file_id": UUID().uuidString,
            "original_filename": filename,
        ]
        if let contentType { object["content_type"] = contentType }
        let data = try JSONSerialization.data(withJSONObject: object)
        return try JSONDecoder().decode(MessageFileRef.self, from: data)
    }

    private func traceEvent(_ json: String) throws -> TraceEventDto {
        try JSONDecoder().decode(TraceEventDto.self, from: Data(json.utf8))
    }
}

private final class SubmissionFixtureProbeClient: NSObject, URLProtocolClient, @unchecked Sendable {
    var completions = 0
    func urlProtocolDidFinishLoading(_ protocol: URLProtocol) { completions += 1 }
    func urlProtocol(_ protocol: URLProtocol, didReceive response: URLResponse, cacheStoragePolicy: URLCache.StoragePolicy) {
        XCTAssertEqual((response as? HTTPURLResponse)?.statusCode, 200)
    }
    func urlProtocol(_ protocol: URLProtocol, didLoad data: Data) {}
    func urlProtocol(_ protocol: URLProtocol, wasRedirectedTo request: URLRequest, redirectResponse: URLResponse) { XCTFail("Unexpected redirect") }
    func urlProtocol(_ protocol: URLProtocol, cachedResponseIsValid cachedResponse: CachedURLResponse) { XCTFail("Unexpected cached response") }
    func urlProtocol(_ protocol: URLProtocol, didFailWithError error: Error) { XCTFail("Unexpected failure: \(error)") }
    func urlProtocol(_ protocol: URLProtocol, didReceive challenge: URLAuthenticationChallenge) { XCTFail("Unexpected authentication challenge") }
    func urlProtocol(_ protocol: URLProtocol, didCancel challenge: URLAuthenticationChallenge) { XCTFail("Unexpected authentication cancellation") }
}

private final class SubmissionIdentityProbeProtocol: URLProtocol, @unchecked Sendable {
    private static let lock = NSLock()
    nonisolated(unsafe) private static var held: SubmissionIdentityProbeProtocol?
    nonisolated(unsafe) private static var onPost: (() -> Void)?
    static func prepare(_ callback: @escaping () -> Void) {
        lock.lock(); defer { lock.unlock() }
        held = nil; onPost = callback
    }
    static func release(id: String, refused: Bool) {
        lock.lock(); let instance = held; held = nil; lock.unlock()
        guard let instance else { XCTFail("Expected the held original request"); return }
        if refused {
            instance.respond(428, #"{"error":{"code":"AI_CONSENT_REQUIRED","message":"Original identity review","ai_disclosures":[{"bot_id":"fixture","bot_name":"Original identity","policy_version":"1"}]}}"#)
        } else {
            instance.respond(201, """
            {"submission_id":"\(id)","message_id":"00000000-0000-4000-8000-000000000002","submission_status":"COMMITTED","accepted_at":"2026-12-28T00:00:00Z"}
            """)
        }
    }
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}
    override func startLoading() {
        let path = request.url!.path
        if request.httpMethod == "POST", path.contains("/api/v2/") {
            Self.lock.lock(); Self.held = self; let callback = Self.onPost; Self.lock.unlock()
            callback?(); return
        }
        if path.hasSuffix("/messages/00000000-0000-4000-8000-000000000002") {
            let parts = path.split(separator: "/")
            let channel = parts[parts.firstIndex(of: "channels")! + 1]
            respond(200, """
            {"msg_id":"00000000-0000-4000-8000-000000000002","channel_id":"\(channel)","sender_type":"user","content":"Original","channel_seq":1}
            """); return
        }
        if path.contains("/submissions/") {
            respond(404, #"{"error":{"code":"SUBMISSION_UNKNOWN","message":"Unknown"}}"#); return
        }
        if path.hasSuffix("/messages") { respond(200, #"{"messages":[],"meta":{}}"#); return }
        respond(200, path.hasSuffix("/members") ? "[]" : "{}")
    }
    private func respond(_ status: Int, _ body: String) {
        client?.urlProtocol(self, didReceive: HTTPURLResponse(url: request.url!, statusCode: status,
            httpVersion: nil, headerFields: ["Content-Type":"application/json"])!, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(body.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }
}

// MARK: - Expired access token recovery

/// Answers by bearer token: "fresh" succeeds, anything else is the gateway's
/// empty auth-middleware 401 unless a body is configured.
private final class AuthStubProtocol: URLProtocol {
    nonisolated(unsafe) static var rejectionBody = Data()
    nonisolated(unsafe) static var seenTokens: [String] = []
    /// While true, an otherwise-valid request answers the gateway's step-up 428.
    nonisolated(unsafe) static var requiresStepUp = false

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        let bearer = request.value(forHTTPHeaderField: "Authorization") ?? ""
        let token = String(bearer.dropFirst("Bearer ".count))
        Self.seenTokens.append(token)
        let ok = token == "fresh"
        let stepUp = ok && Self.requiresStepUp
        let status = stepUp ? 428 : ok ? 200 : 401
        let body = stepUp
            ? Data(#"{"code":"recent_authentication_required","detail":"Confirm your identity"}"#.utf8)
            : ok ? Data("{}".utf8) : Self.rejectionBody
        let response = HTTPURLResponse(
            url: request.url!, statusCode: status, httpVersion: nil, headerFields: nil
        )!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: body)
        client?.urlProtocolDidFinishLoading(self)
    }

    override func stopLoading() {}
}

final class APIClientReauthenticationTests: XCTestCase {
    private let base = URL(string: "https://example.test/api/v1")!

    private var session: URLSession {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [AuthStubProtocol.self]
        return URLSession(configuration: config)
    }

    override func setUp() {
        AuthStubProtocol.rejectionBody = Data()
        AuthStubProtocol.seenTokens = []
        AuthStubProtocol.requiresStepUp = false
    }

    func testRecentAuthRequirementConfirmsIdentityThenRetries() async throws {
        AuthStubProtocol.requiresStepUp = true
        let prompts = LockedBox(0)
        let api = APIClient(baseURL: base, token: "fresh", session: session, confirmIdentity: {
            prompts.mutate { $0 += 1 }
            AuthStubProtocol.requiresStepUp = false
            return true
        })
        _ = try await api.getJSON("/passkeys", as: JSONValue.self)
        XCTAssertEqual(prompts.value, 1)
        XCTAssertEqual(AuthStubProtocol.seenTokens, ["fresh", "fresh"])
    }

    func testCancelledIdentityConfirmationDoesNotRetry() async {
        AuthStubProtocol.requiresStepUp = true
        let api = APIClient(baseURL: base, token: "fresh", session: session, confirmIdentity: { false })
        do {
            _ = try await api.getJSON("/passkeys", as: JSONValue.self)
            XCTFail("expected cancellation")
        } catch APIError.identityConfirmationCancelled {
        } catch {
            XCTFail("unexpected error \(error)")
        }
        XCTAssertEqual(AuthStubProtocol.seenTokens, ["fresh"])
    }

    func testExpiredTokenRefreshesOnceAndRetries() async throws {
        let rejected = LockedBox<[String]>([])
        let api = APIClient(baseURL: base, token: "stale", session: session) { token in
            rejected.mutate { $0.append(token) }
            return "fresh"
        }
        _ = try await api.getJSON("/ping", as: JSONValue.self)
        XCTAssertEqual(rejected.value, ["stale"])
        XCTAssertEqual(AuthStubProtocol.seenTokens, ["stale", "fresh"])
    }

    func testRejectedRetryIsNotRefreshedAgain() async {
        let calls = LockedBox(0)
        let api = APIClient(baseURL: base, token: "stale", session: session) { _ in
            calls.mutate { $0 += 1 }
            return "also-stale"
        }
        await assertUnauthorized { _ = try await api.getJSON("/ping", as: JSONValue.self) }
        XCTAssertEqual(calls.value, 1)
    }

    func testUnrenewableSessionSurfacesUnauthorized() async {
        let api = APIClient(baseURL: base, token: "stale", session: session) { _ in nil }
        await assertUnauthorized { _ = try await api.getJSON("/ping", as: JSONValue.self) }
    }

    func testCredentialErrorsWithDetailAreNotSessionExpiry() async {
        AuthStubProtocol.rejectionBody = Data(#"{"detail":"current password is incorrect"}"#.utf8)
        let api = APIClient(baseURL: base, token: "stale", session: session) { _ in
            XCTFail("a 401 with a detail is a credential error, not an expired session")
            return "fresh"
        }
        do {
            _ = try await api.getJSON("/ping", as: JSONValue.self)
            XCTFail("expected a credential error")
        } catch APIError.http(let status, let detail) {
            XCTAssertEqual(status, 401)
            XCTAssertEqual(detail, "current password is incorrect")
        } catch {
            XCTFail("unexpected error \(error)")
        }
    }

    private func assertUnauthorized(_ operation: () async throws -> Void) async {
        do {
            try await operation()
            XCTFail("expected APIError.unauthorized")
        } catch APIError.unauthorized {
        } catch {
            XCTFail("unexpected error \(error)")
        }
    }
}

private final class LockedBox<Value>: @unchecked Sendable {
    private let lock = NSLock()
    private var stored: Value

    init(_ value: Value) { stored = value }

    var value: Value { lock.withLock { stored } }

    func mutate(_ body: (inout Value) -> Void) { lock.withLock { body(&stored) } }
}

import CheersA2UI

final class A2UILensTests: XCTestCase {
    func testA2UIDocumentParsesCatalogAndResolvesPaths() throws {
        let json = try JSONDecoder().decode(JSONValue.self, from: Data("""
        {
          "a2ui": "1.0",
          "messages": [
            {
              "version": "1.0",
              "createSurface": {
                "surfaceId": "report",
                "components": [
                  {"id": "root", "component": "Column", "children": ["title", "topic", "flag", "go"]},
                  {"id": "title", "component": "Text", "text": "Prepare"},
                  {"id": "topic", "component": "TextField", "label": "Topic", "value": {"@path": "/report/topic"},
                   "@checks": [{"condition": {"@call": "required", "value": {"@path": "/report/topic"}}, "message": "Required"}]},
                  {"id": "flag", "component": "CheckBox", "label": "Include", "value": {"@path": "/report/include"}},
                  {"id": "go", "component": "Button", "label": "Send", "action": {"event": {"name": "cheers.compose", "context": {"actionId": "report.prepare"}}}}
                ],
                "dataModel": {
                  "report": {"topic": "Q4", "include": true}
                }
              }
            }
          ]
        }
        """.utf8))

        XCTAssertEqual(inferNativeLens(path: "report.a2ui.json", data: nil), "a2ui")
        XCTAssertEqual(inferNativeLens(path: "custom.json", data: json), "a2ui")

        let a2uiData = try JSONEncoder().encode(json)
        let doc = try A2UIDocument.parse(data: a2uiData)
        let surface = try XCTUnwrap(doc.surfaces.first)
        XCTAssertEqual(surface.id, "report")
        XCTAssertEqual(surface.rootId, "root")
        XCTAssertEqual(A2UIPath.read("/report/topic", from: .object(surface.data))?.stringValue, "Q4")
        XCTAssertEqual(A2UIPath.read("/report/include", from: .object(surface.data))?.boolValue, true)

        let updated = A2UIPath.write(.string("Q1"), to: "/report/topic", in: surface.data)
        XCTAssertEqual(A2UIPath.read("/report/topic", from: .object(updated))?.stringValue, "Q1")
    }
}

final class PairingPhaseTests: XCTestCase {
    private func resolve(_ status: PairingHosts.Host.Status, online: Bool = false, expired: Bool = false,
                         revoked: String? = nil,
                         botId: String = "bot", hostId: String = "new") -> PairingPhase {
        let response = PairingHosts(botId: "bot", hosts: [
            .init(hostId: "old", status: .active, online: true, revokedAt: nil),
            .init(hostId: "new", status: status, online: online, revokedAt: revoked)
        ])
        return .resolve(response, botId: botId, hostId: hostId, expired: expired)
    }

    func testMatchBotAndDeviceBeforeReportingSuccess() {
        XCTAssertEqual(resolve(.pending), .waiting)
        XCTAssertEqual(resolve(.active, online: true, botId: "different"), .unavailable)
        XCTAssertEqual(resolve(.active, online: true, hostId: "absent"), .unavailable)
        XCTAssertEqual(resolve(.active, online: true, revoked: "now"), .unavailable)
        XCTAssertEqual(resolve(.standby, online: true), .standby)
        XCTAssertEqual(resolve(.disabled, online: true), .unavailable)
        XCTAssertEqual(resolve(.unknown, online: true), .unavailable)
    }

    func testExpiryOnlyAppliesToPendingDevices() {
        XCTAssertEqual(resolve(.pending, expired: true), .expired)
        XCTAssertEqual(resolve(.active, expired: true), .connecting)
        XCTAssertEqual(resolve(.active, online: true, expired: true), .online)
    }

    func testControlOnlyBridgeAndTransientFailure() throws {
        let json = #"{"bot_id":"b","hosts":[{"host_id":"h","status":"active","online":false,"connected_at":"2026-01-01T10:00:00Z"}]}"#
        let controlOnly = try JSONDecoder().decode(PairingHosts.self, from: Data(json.utf8))
        let online = PairingHosts(botId: "b", hosts: [.init(hostId: "h", status: .active, online: true, revokedAt: nil)])
        var progress = PairingPhase.Progress()
        func observe(_ list: PairingHosts?) {
            progress.update(list, botId: "b", hostId: "h", expired: false)
        }
        observe(controlOnly)
        XCTAssertEqual(progress.phase, .connecting)
        observe(online)
        observe(nil)
        XCTAssertTrue(progress.checkFailed)
        XCTAssertEqual(progress.phase, .online)
        observe(controlOnly)
        XCTAssertFalse(progress.checkFailed)
        XCTAssertEqual(progress.phase, .offline)
        observe(controlOnly)
        XCTAssertEqual(progress.phase, .offline)
        observe(online)
        XCTAssertEqual(progress.phase, .online)
    }

    func testPendingCodeWithoutDevice() throws {
        let json = #"{"bot_id":"b","pairing_state":"pending","hosts":[]}"#
        var list = try JSONDecoder().decode(PairingHosts.self, from: Data(json.utf8))
        XCTAssertEqual(PairingPhase.resolve(list, botId: "b", hostId: "h", expired: false), .waiting)
        list.pairingState = .expired
        XCTAssertEqual(PairingPhase.resolve(list, botId: "b", hostId: "h", expired: false), .expired)
        list.pairingState = .revoked
        XCTAssertEqual(PairingPhase.resolve(list, botId: "b", hostId: "h", expired: false), .unavailable)
    }

    func testDecodeScopedHosts() throws {
        let json = #"{"bot_id":"b","hosts":[{"host_id":"h","status":"pending","online":false}]}"#
        let list = try JSONDecoder().decode(PairingHosts.self, from: Data(json.utf8))
        XCTAssertEqual(PairingPhase.resolve(list, botId: "b", hostId: "h", expired: false), .waiting)
    }
}

private final class PairingStubProtocol: URLProtocol {
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        let url = request.url!
        let status: Int
        let body: String
        switch (request.httpMethod, url.path) {
        case ("GET", "/bots/b/hosts"):
            status = 200
            body = #"{"bot_id":"b","hosts":[{"host_id":"different","status":"active","online":true}]}"#
        case ("POST", "/bots/b/hosts"):
            status = 200
            body = #"{"bot_id":"b","host_id":"h","pairing_code":"test","pairing_id":"p","ttl_secs":60}"#
        case ("DELETE", "/bots/b/hosts/h/pairing"):
            status = url.host == "race.test" ? 409 : 200
            body = #"{}"#
        default:
            XCTFail("Unexpected request: \(request)")
            status = 404
            body = #"{}"#
        }
        let response = HTTPURLResponse(url: url, statusCode: status, httpVersion: nil, headerFields: nil)!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(body.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }

    override func stopLoading() {}
}

extension PairingPhaseTests {
    @MainActor
    func testResumedPairingIgnoresAnotherOnlineDevice() async {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [PairingStubProtocol.self]
        let api = APIClient(baseURL: URL(string: "https://resume.test")!, token: "test",
                            session: URLSession(configuration: config))
        var observed: [PairingPhase?] = []
        await PairingPhase.monitor(api, botId: "b", hostId: "h", expires: nil) { observed.append($0.phase) }
        XCTAssertEqual(observed, [.unavailable])
    }

    @MainActor
    func testBackOnlyCancelsPendingPairings() async throws {
        for host in ["pending.test", "race.test"] {
            let config = URLSessionConfiguration.ephemeral
            config.protocolClasses = [PairingStubProtocol.self]
            let api = APIClient(baseURL: URL(string: "https://\(host)")!, token: "test",
                                session: URLSession(configuration: config))
            let model = BotConnectionModel()
            await model.prepare(api, botId: "b", agent: .claude, mode: .code)
            XCTAssertEqual(model.pairing?.progress.phase, .waiting)
            await model.revoke(api)
            if host == "race.test" {
                XCTAssertNotNil(model.error)
                XCTAssertEqual(model.pairing?.code.hostId, "h")
            } else {
                XCTAssertNil(model.error)
                XCTAssertNil(model.pairing)
            }
        }
    }
}
