// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "CheersA2UI",
    platforms: [
        .iOS(.v17),
        .macOS(.v14),
    ],
    products: [
        .library(
            name: "CheersA2UI",
            targets: ["CheersA2UI"]
        ),
    ],
    targets: [
        .target(
            name: "CheersA2UI"
        ),
        .testTarget(
            name: "CheersA2UITests",
            dependencies: ["CheersA2UI"]
        ),
    ]
)
