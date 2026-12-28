import Foundation
import SwiftProtobuf
import CheersContracts

func testSharedFixtures() throws {
        let path = ProcessInfo.processInfo.environment["CHEERS_CONTRACT_FIXTURES"]!
        let cases = try JSONSerialization.jsonObject(with: Data(contentsOf: URL(fileURLWithPath: path))) as! [[String: Any]]
        for fixture in cases {
            let input = try JSONSerialization.data(withJSONObject: fixture["input"]!, options: [.fragmentsAllowed])
            let reject = fixture["reject"] as? Bool == true
            let id = fixture["id"] as! String
            do {
                let result: Data
                if fixture["type"] as? String == "send" {
                    result = try CheersChatV1SendMessageRequest(jsonUTF8Data: input).jsonUTF8Data()
                } else if fixture["type"] as? String == "send_v2" {
                    result = try CheersChatV2SendMessageRequest(jsonUTF8Data: input).jsonUTF8Data()
                } else if fixture["type"] as? String == "receipt" {
                    result = try CheersChatV2SubmissionReceipt(jsonUTF8Data: input).jsonUTF8Data()
                } else if fixture["type"] as? String == "error" {
                    result = try CheersChatV2ErrorEnvelope(jsonUTF8Data: input).jsonUTF8Data()
                } else {
                    result = try CheersTestingV1JsonCompatibilitySample(jsonUTF8Data: input).jsonUTF8Data()
                }
                precondition(!reject, "\(id) accepted invalid input")
                if !reject {
                    let actual = try JSONSerialization.jsonObject(with: result)
                    let normalized = try JSONSerialization.data(withJSONObject: actual, options: [.sortedKeys])
                    let expected = try JSONSerialization.data(withJSONObject: fixture["expected"]!, options: [.sortedKeys])
                    precondition(normalized == expected, id)
                }
            } catch {
                precondition(reject, "\(id) rejected valid input: \(error)")
            }
        }
    }

try testSharedFixtures()
print("Swift ProtoJSON fixtures passed")
