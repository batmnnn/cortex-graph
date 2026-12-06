// swift-tools-version: 5.10
import PackageDescription

let package = Package(
    name: "CortexOS",
    platforms: [
        .macOS(.v14)
    ],
    products: [
        .library(name: "CortexBridge", targets: ["CortexBridge"]),
        .library(name: "CortexPerception", targets: ["CortexPerception"]),
        .library(name: "CortexLocalAI", targets: ["CortexLocalAI"]),
        .library(name: "CortexHUD", targets: ["CortexHUD"]),
        .library(name: "CortexGraphStudio", targets: ["CortexGraphStudio"]),
        .executable(name: "CortexApp", targets: ["CortexApp"])
    ],
    targets: [
        .target(
            name: "CortexBridge",
            path: "Sources/Bridge",
            linkerSettings: [
                .linkedFramework("Security", .when(platforms: [.macOS])),
                .linkedFramework("ApplicationServices", .when(platforms: [.macOS]))
            ]
        ),
        .target(
            name: "CortexPerception",
            dependencies: ["CortexBridge"],
            path: "Sources/Perception"
        ),
        .target(
            name: "CortexLocalAI",
            dependencies: ["CortexBridge"],
            path: "Sources/LocalAI"
        ),
        .target(
            name: "CortexHUD",
            dependencies: ["CortexBridge"],
            path: "Sources/HUD",
            linkerSettings: [
                .linkedFramework("Carbon", .when(platforms: [.macOS]))
            ]
        ),
        .target(
            name: "CortexGraphStudio",
            dependencies: ["CortexBridge"],
            path: "Sources/GraphStudio"
        ),
        .executableTarget(
            name: "CortexApp",
            dependencies: [
                "CortexBridge",
                "CortexPerception",
                "CortexLocalAI",
                "CortexHUD",
                "CortexGraphStudio"
            ],
            path: "Sources/CortexApp"
        ),
        .testTarget(
            name: "CortexBridgeTests",
            dependencies: ["CortexBridge"],
            path: "Tests/CortexBridgeTests"
        )
    ]
)
