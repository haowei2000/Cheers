// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "CheersContracts",
    products: [.library(name: "CheersContracts", targets: ["CheersContracts"])],
    dependencies: [
        .package(url: "https://github.com/apple/swift-protobuf.git", exact: "1.33.3")
    ],
    targets: [
        .target(
            name: "CheersContracts",
            dependencies: [.product(name: "SwiftProtobuf", package: "swift-protobuf")],
            path: "generated/swift"
        ),
        .executableTarget(name: "ContractFixtures", dependencies: ["CheersContracts"], path: "swift/Tests/ContractTests")
    ]
)
