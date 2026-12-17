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
        XCTAssertTrue(serverIdentity.waitForExistence(timeout: 10))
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
