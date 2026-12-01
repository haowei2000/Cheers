import XCTest
@testable import CheersA2UI

final class CheersA2UITests: XCTestCase {
    func testParsesCreateSurfaceAndResolvesPaths() throws {
        let data = Data("""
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
        """.utf8)

        let doc = try A2UIDocument.parse(data: data)
        let surface = try XCTUnwrap(doc.surfaces.first)
        XCTAssertEqual(surface.id, "report")
        XCTAssertEqual(surface.rootId, "root")
        XCTAssertEqual(A2UIPath.read("/report/topic", from: .object(surface.data))?.stringValue, "Q4")
        XCTAssertEqual(A2UIPath.read("/report/include", from: .object(surface.data))?.boolValue, true)

        let updated = A2UIPath.write(.string("Q1"), to: "/report/topic", in: surface.data)
        XCTAssertEqual(A2UIPath.read("/report/topic", from: .object(updated))?.stringValue, "Q1")
    }
}
