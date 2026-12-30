// swift-tools-version: 5.9
import PackageDescription
let package = Package(
    name: "CheersSubmissionCore",
    platforms: [.macOS(.v13), .iOS(.v17)],
    products: [.library(name: "CheersSubmissionCore", type: .static, targets: ["CheersSubmissionCore"])],
    dependencies: [.package(path: "../../../packages/cheers-contracts"), .package(url: "https://github.com/apple/swift-protobuf.git", exact: "1.33.3")],
    targets: [
        .target(name: "CheersSubmissionCore", dependencies: [.product(name: "CheersContracts", package: "cheers-contracts"), .product(name: "SwiftProtobuf", package: "swift-protobuf")]),
        .executableTarget(name: "SubmissionChecks", dependencies: ["CheersSubmissionCore", .product(name: "CheersContracts", package: "cheers-contracts")], path: "Checks")
    ]
)
