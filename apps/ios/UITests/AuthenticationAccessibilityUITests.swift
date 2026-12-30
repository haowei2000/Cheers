import XCTest

final class AuthenticationAccessibilityUITests: XCTestCase {
    func testGitTraceDetailFixture() {
        let app = XCUIApplication()
        app.launchArguments += [
            "-ui-testing-git-trace",
            "-AppleLanguages", "(en)",
            "-AppleLocale", "en_US"
        ]
        app.launch()

        let detail = app.scrollViews["git-trace-detail"]
        XCTAssertTrue(detail.waitForExistence(timeout: 10))
        XCTAssertTrue(app.staticTexts["feature/tool-presentation"].exists)
        XCTAssertTrue(app.buttons["Copy command"].exists)

        let attachment = XCTAttachment(screenshot: app.screenshot())
        attachment.name = "git-status-detail-dark"
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    func testProductionIdentityAtLargestAccessibilityTextSize() {
        let app = XCUIApplication()
        app.launchArguments += [
            "-ui-testing-reset-session",
            "-AppleLanguages", "(en)",
            "-AppleLocale", "en_US",
            "-UIPreferredContentSizeCategoryName",
            "UICTContentSizeCategoryAccessibilityExtraExtraExtraLarge"
        ]
        app.launch()

        let serverIdentity = app.buttons["server-identity-card"]
        XCTAssertTrue(serverIdentity.waitForExistence(timeout: 10))
        XCTAssertEqual(serverIdentity.label, "Server, Cheers Cloud")
        XCTAssertTrue(app.buttons["Sign in"].exists)
    }

    func testCustomServerWarningAtLargestAccessibilityTextSize() {
        let app = XCUIApplication()
        app.launchArguments += [
            "-ui-testing-reset-session",
            "-AppleLanguages", "(en)",
            "-AppleLocale", "en_US",
            "-UIPreferredContentSizeCategoryName",
            "UICTContentSizeCategoryAccessibilityExtraExtraExtraLarge"
        ]
        app.launch()

        let serverIdentity = app.buttons["server-identity-card"]
        let serverReady = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "exists == true AND hittable == true"),
            object: serverIdentity
        )
        XCTAssertEqual(XCTWaiter.wait(for: [serverReady], timeout: 10), .completed)
        serverIdentity.tap()

        let serverField = app.textFields["server-url-field"]
        XCTAssertTrue(serverField.waitForExistence(timeout: 5))
        serverField.tap()
        serverField.typeKey("a", modifierFlags: .command)
        serverField.typeText("http://localhost:30080/api/v1")

        XCTAssertTrue(serverIdentity.waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["Accounts and data on this server may differ from Cheers Cloud."].exists)
    }
}

/// Runs the production ChatView, ChatModel, APIClient and durable outbox.
/// HTTP is a debug-only fixture; physical devices and live Gateway parity are separate.
final class SubmissionRecoveryUITests: XCTestCase {
    @MainActor private func launch(_ mode: String, channel: String = UUID().uuidString) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments += ["-ui-testing-reset-session", "-ui-testing-submission", "-ui-testing-disable-animations", "-AppleLanguages", "(en)", "-AppleLocale", "en_US"]
        app.launchEnvironment["CHEERS_SUBMISSION_MODE"] = mode
        app.launchEnvironment["CHEERS_SUBMISSION_CHANNEL"] = channel
        app.launch()
        XCTAssertTrue(app.descendants(matching: .any)["message-composer"].waitForExistence(timeout: 15))
        let navigationBar = app.navigationBars.firstMatch
        let status = app.staticTexts["submission-fixture-status"]
        XCTAssertTrue(navigationBar.exists)
        XCTAssertTrue(navigationBar.buttons["Search messages"].isHittable)
        XCTAssertTrue(navigationBar.buttons["Channel options"].isHittable)
        XCTAssertLessThanOrEqual(
            navigationBar.frame.maxY, status.frame.minY,
            "Fixture controls must stay below the native chat navigation bar"
        )
        return app
    }
    @MainActor private func waitStatus(_ text: String, app: XCUIApplication) {
        let status = app.staticTexts["submission-fixture-status"]
        let matched = XCTNSPredicateExpectation(predicate: NSPredicate(format: "label CONTAINS %@", text), object: status)
        XCTAssertEqual(XCTWaiter.wait(for: [matched], timeout: 15), .completed)
    }
    @MainActor private func enter(_ text: String, app: XCUIApplication) {
        let field = app.descendants(matching: .any)["message-composer"]
        field.tap()
        // A tap can place the caret before the retained pending draft. Select
        // through UIKit's visible edit menu: iPad can ignore a synthetic Cmd+A
        // while leaving the insertion point at the beginning of that draft.
        let previousValue = field.value as? String ?? ""
        if !previousValue.isEmpty && previousValue != field.placeholderValue {
            field.press(forDuration: 1)
            let selectAll = app.descendants(matching: .any)
                .matching(NSPredicate(format: "label == %@", "Select All")).firstMatch
            let selectionAction = app.descendants(matching: .any)
                .matching(NSPredicate(format: "label IN %@", ["Select All", "Cut"])).firstMatch
            XCTAssertTrue(selectionAction.waitForExistence(timeout: 5), "Show native text-selection actions")
            if selectAll.exists {
                selectAll.tap()
            }
            // If UIKit already selected the entire single-word draft, it offers
            // Cut instead of Select All. Delete the selection without changing
            // the device clipboard, then prove the whole field is empty below.
            field.typeText(XCUIKeyboardKey.delete.rawValue)
        }
        // An empty UITextField can expose its placeholder as the raw AX value.
        let clearedValue = field.value as? String ?? ""
        XCTAssertTrue(
            clearedValue.isEmpty || clearedValue == field.placeholderValue,
            "Clear the composer before replacing its draft; observed: \(clearedValue)"
        )
        field.typeText(text)
        XCTAssertEqual(field.value as? String, text)
    }
    @MainActor private func send(_ app: XCUIApplication) {
        let button = app.buttons["Send message"]
        let enabled = XCTNSPredicateExpectation(predicate: NSPredicate(format: "enabled == true"), object: button)
        XCTAssertEqual(XCTWaiter.wait(for: [enabled], timeout: 10), .completed)
        button.tap()
    }
    @MainActor private func capture(_ name: String, app: XCUIApplication) {
        let image = XCTAttachment(screenshot: app.screenshot())
        image.name = name; image.lifetime = .keepAlways; add(image)
    }

    @MainActor private func addContext(_ name: String, app: XCUIApplication) {
        app.buttons["Add message options"].tap()
        app.buttons["Add context"].tap()
        XCTAssertTrue(app.navigationBars["Add context"].waitForExistence(timeout: 5))
        app.buttons[name].tap()
        XCTAssertTrue(app.buttons["Remove \(name)"].waitForExistence(timeout: 5))
    }

    @MainActor func testSessionSelectionPreservesHistoryAndDraft() throws {
        let app = launch("targets")
        let target = "aaaaaaaa-0000-4000-8000-000000000001"
        XCTAssertTrue(app.staticTexts["History 60"].waitForExistence(timeout: 10))
        enter("Original", app: app)
        func rows() -> [XCUIElement] {
            app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'History '"))
                .allElementsBoundByIndex.filter { $0.isHittable }.sorted { $0.frame.midY < $1.frame.midY }
        }
        let current = rows()
        try XCTUnwrap(current.dropFirst(current.count / 2).first).swipeDown(velocity: .slow)
        let visible = rows()
        let anchor = try XCTUnwrap(visible.dropFirst().dropLast().first)
        let label = anchor.label
        let y = anchor.frame.midY
        let order = visible.map(\.label)
        XCTAssertFalse(order.contains("History 60"))
        app.buttons["Add message options"].tap()
        app.buttons["Choose session"].tap()
        let choice = app.buttons["select-session-" + target]
        XCTAssertTrue(choice.waitForExistence(timeout: 5))
        choice.tap()
        XCTAssertTrue(choice.waitForNonExistence(timeout: 5))
        XCTAssertEqual(app.descendants(matching: .any)["message-composer"].value as? String, "Original")
        XCTAssertEqual(app.staticTexts[label].frame.midY, y, accuracy: 1)
        XCTAssertEqual(rows().map(\.label), order)
        send(app)
        waitStatus("target: " + target, app: app)
    }

    @MainActor func testAutoAfterSelectionOmitsSession() throws {
        let app = launch("targets")
        func openPicker() {
            app.buttons["Add message options"].tap()
            app.buttons["Choose session"].tap()
        }
        openPicker()
        let choice = app.buttons["select-session-aaaaaaaa-0000-4000-8000-000000000001"]
        XCTAssertTrue(choice.waitForExistence(timeout: 5))
        choice.tap()
        XCTAssertTrue(choice.waitForNonExistence(timeout: 5))
        openPicker()
        let auto = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Auto'")).firstMatch
        XCTAssertTrue(auto.waitForExistence(timeout: 5))
        auto.tap()
        XCTAssertTrue(auto.waitForNonExistence(timeout: 5))
        enter("D-043.5 admitted Auto target B", app: app)
        send(app)
        waitStatus("Auto request: ", app: app)
        let label = app.staticTexts["submission-fixture-status"].label
        let data = try XCTUnwrap(Data(base64Encoded: String(label.dropFirst("Auto request: ".count))))
        let request = try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [String: Any])
        XCTAssertNil(request["session_id"])
        let attachment = XCTAttachment(data: data, uniformTypeIdentifier: "public.json")
        attachment.name = "d043-auto.json"
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    @MainActor func testDelayedReceiptPreservesLaterSelectedContext() {
        let app = launch("delayed")
        addContext("Plan", app: app)
        enter("Original", app: app); send(app)
        waitStatus("refs: channel.plan.read", app: app)
        enter("Later instruction", app: app)
        addContext("Recent decisions", app: app)
        app.buttons["Release fixture response"].tap()
        XCTAssertTrue(app.staticTexts["Original"].waitForExistence(timeout: 10))
        XCTAssertFalse(app.buttons["Remove Plan"].exists)
        XCTAssertTrue(app.buttons["Remove Recent decisions"].exists)
        XCTAssertEqual(app.descendants(matching: .any)["message-composer"].value as? String, "Later instruction")
        waitStatus("Posts: 1; grants: 0", app: app)
        capture("submission-delayed-selected-context", app: app)
    }

    @MainActor func testChangedPolicyRequiresAnotherReviewBeforeRetry() {
        let app = launch("policy-change")
        enter("Original", app: app); send(app)
        XCTAssertTrue(app.staticTexts["Original policy"].waitForExistence(timeout: 10))
        app.buttons["Agree & Send"].tap()
        XCTAssertTrue(app.staticTexts["Updated policy requires review"].waitForExistence(timeout: 10))
        waitStatus("Posts: 2; grants: 1; identical: true", app: app)
        app.buttons["Not now"].tap()
        XCTAssertFalse(app.staticTexts["Original"].exists)
        XCTAssertEqual(app.descendants(matching: .any)["message-composer"].value as? String, "Original")
        app.buttons["Retry"].tap()
        XCTAssertTrue(app.staticTexts["Updated policy requires review"].waitForExistence(timeout: 10))
        app.buttons["Agree & Send"].tap()
        XCTAssertTrue(app.staticTexts["Original"].waitForExistence(timeout: 10))
        waitStatus("Posts: 3; grants: 2; identical: true", app: app)
        waitStatus("policies: 1,2", app: app)
        XCTAssertFalse((app.descendants(matching: .any)["message-composer"].value as? String ?? "").contains("Original"))
        capture("submission-changed-policy-review", app: app)
    }

    @MainActor func testGrantConflictRefreshesPolicyBeforeAnotherApproval() {
        let app = launch("grant-policy-change")
        enter("Original", app: app); send(app)
        XCTAssertTrue(app.staticTexts["Original policy"].waitForExistence(timeout: 10))
        app.buttons["Agree & Send"].tap()
        XCTAssertTrue(app.staticTexts["Updated policy requires review"].waitForExistence(timeout: 10))
        waitStatus("Posts: 2; grants: 0; identical: true", app: app)
        app.buttons["Not now"].tap()
        XCTAssertFalse(app.staticTexts["Original"].exists)
        XCTAssertEqual(app.descendants(matching: .any)["message-composer"].value as? String, "Original")
        app.buttons["Retry"].tap()
        XCTAssertTrue(app.staticTexts["Updated policy requires review"].waitForExistence(timeout: 10))
        app.buttons["Agree & Send"].tap()
        XCTAssertTrue(app.staticTexts["Original"].waitForExistence(timeout: 10))
        waitStatus("Posts: 3; grants: 1; identical: true", app: app)
        waitStatus("policies: 2", app: app)
        capture("submission-grant-conflict-review", app: app)
    }

    @MainActor func testDelayedReceiptPreservesLaterDraft() {
        let app = launch("delayed")
        enter("Original", app: app); send(app); waitStatus("Posts: 1", app: app)
        enter("Later instruction", app: app)
        app.buttons["Release fixture response"].tap()
        XCTAssertTrue(app.staticTexts["Original"].waitForExistence(timeout: 10))
        XCTAssertEqual(app.descendants(matching: .any)["message-composer"].value as? String, "Later instruction")
        waitStatus("Posts: 1; grants: 0", app: app)
        capture("submission-delayed-receipt", app: app)
    }

    @MainActor func testRelaunchRecoversOriginalSendWithoutAnotherPost() {
        let app = launch("offline")
        enter("Original", app: app); send(app)
        XCTAssertTrue(app.buttons["Retry"].waitForExistence(timeout: 15))
        waitStatus("Posts: 1", app: app)
        app.terminate()
        app.launchEnvironment["CHEERS_SUBMISSION_MODE"] = "committed"
        app.launch()
        XCTAssertTrue(app.staticTexts["Original"].waitForExistence(timeout: 15))
        XCTAssertFalse(app.buttons["Retry"].exists)
        XCTAssertFalse((app.descendants(matching: .any)["message-composer"].value as? String ?? "").contains("Original"))
        waitStatus("Posts: 0; grants: 0", app: app)
        capture("submission-relaunch-recovery", app: app)
    }

    @MainActor func testCancelConsentAndReviewedRetryRetainOriginalBytes() {
        let app = launch("consent")
        enter("Original", app: app); send(app)
        XCTAssertTrue(app.buttons["Not now"].waitForExistence(timeout: 15))
        app.buttons["Not now"].tap()
        waitStatus("Posts: 1; grants: 0", app: app)
        XCTAssertEqual(app.descendants(matching: .any)["message-composer"].value as? String, "Original")
        app.buttons["Retry"].tap()
        XCTAssertTrue(app.buttons["Agree & Send"].waitForExistence(timeout: 10))
        app.buttons["Agree & Send"].tap()
        waitStatus("Posts: 2; grants: 1; identical: true", app: app)
        XCTAssertTrue(app.staticTexts["Original"].waitForExistence(timeout: 10))
        XCTAssertFalse((app.descendants(matching: .any)["message-composer"].value as? String ?? "").contains("Original"))
        capture("submission-consent-retry", app: app)
    }
}

/// Selected separately by the native_submissions_e2e fixture with its temporary
/// ordinary-user identity. Absence of the fixture is a failure, never a skip.
final class SubmissionGatewayUITests: XCTestCase {
    func testGatewayRouteAndPinnedCertificate() async throws {
        let environment = ProcessInfo.processInfo.environment
        let root = try XCTUnwrap(URL(string: try XCTUnwrap(environment["CHEERS_NATIVE_GATEWAY"])))
        let pin = environment["CHEERS_NATIVE_TLS_SHA256"]
        let session = try NativeAcceptanceTransport.session(root: root, certificateSHA256: pin)
        defer { session.invalidateAndCancel() }
        let request = URLRequest(url: root.appendingPathComponent("__native_test/probe"))
        let (data, response) = try await session.data(for: request)
        XCTAssertEqual((response as? HTTPURLResponse)?.statusCode, 200)
        XCTAssertEqual(String(decoding: data, as: UTF8.self), "cheers-native-probe")
        if let pin {
            let wrong = (pin.first == "0" ? "1" : "0") + pin.dropFirst()
            let rejected = try NativeAcceptanceTransport.session(root: root, certificateSHA256: wrong)
            defer { rejected.invalidateAndCancel() }
            do {
                _ = try await rejected.data(for: request)
                XCTFail("The physical-device route must reject a different certificate")
            } catch { /* An explicit wrong pin must fail before HTTP delivery. */ }
        }
    }

    @MainActor func testRealGatewayLostResponseAndAgentResult() async throws {
        let environment = ProcessInfo.processInfo.environment
        let root = try XCTUnwrap(environment["CHEERS_NATIVE_GATEWAY"])
        let session = try NativeAcceptanceTransport.session(root: try XCTUnwrap(URL(string: root)),
            certificateSHA256: environment["CHEERS_NATIVE_TLS_SHA256"])
        defer { session.invalidateAndCancel() }
        // Cold XCTest startup must finish before the host starts its live Agent
        // and execution deadline. The response releases this case only once the
        // Agent and the channel's existing default route are ready.
        var readinessRequest = URLRequest(url: try XCTUnwrap(URL(string: root + "/__native_test/client_ready")))
        readinessRequest.httpMethod = "POST"
        let (_, readinessResponse) = try await session.data(for: readinessRequest)
        XCTAssertEqual((readinessResponse as? HTTPURLResponse)?.statusCode, 200)
        let app = XCUIApplication()
        app.launchArguments += ["-ui-testing-reset-session", "-ui-testing-submission", "-AppleLanguages", "(en)", "-AppleLocale", "en_US"]
        for key in ["GATEWAY", "USER", "TOKEN", "CHANNEL"] {
            app.launchEnvironment["CHEERS_NATIVE_" + key] = try XCTUnwrap(environment["CHEERS_NATIVE_" + key])
        }
        app.launchEnvironment["CHEERS_NATIVE_TLS_SHA256"] = environment["CHEERS_NATIVE_TLS_SHA256"]
        app.launchEnvironment["CHEERS_SUBMISSION_CHANNEL"] = environment["CHEERS_NATIVE_CHANNEL"]
        app.launchEnvironment["CHEERS_SUBMISSION_MODE"] = "live"
        app.launch()
        let field = app.descendants(matching: .any)["message-composer"]
        XCTAssertTrue(field.waitForExistence(timeout: 15))
        field.tap(); field.typeText("Original")
        let send = app.buttons["Send message"]
        let enabled = XCTNSPredicateExpectation(predicate: NSPredicate(format: "enabled == true"), object: send)
        let readiness = await XCTWaiter.fulfillment(of: [enabled], timeout: 10)
        XCTAssertEqual(readiness, .completed)
        send.tap()
        XCTAssertTrue(app.buttons["Retry"].waitForExistence(timeout: 15))
        XCTAssertEqual(field.value as? String, "Original")
        var release = URLRequest(url: try XCTUnwrap(URL(string: root + "/__native_test/release_receipt")))
        release.httpMethod = "POST"
        let (_, response) = try await session.data(for: release)
        XCTAssertEqual((response as? HTTPURLResponse)?.statusCode, 200)
        app.buttons["Retry"].tap()
        XCTAssertTrue(app.staticTexts["Original"].waitForExistence(timeout: 15))
        app.terminate(); app.launch()
        XCTAssertTrue(app.staticTexts["Browser Agent result"].waitForExistence(timeout: 20))
        XCTAssertFalse((app.descendants(matching: .any)["message-composer"].value as? String ?? "").contains("Original"))
        let image = XCTAttachment(screenshot: app.screenshot())
        image.name = "native-gateway-recovery"; image.lifetime = .keepAlways; add(image)
    }
}
