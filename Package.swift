// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "macaxctl",
    platforms: [
        .macOS(.v14)
    ],
    products: [
        .executable(name: "macaxctl", targets: ["macaxctl"])
    ],
    targets: [
        .executableTarget(
            name: "macaxctl",
            path: "Sources/macaxctl",
            linkerSettings: [
                .linkedFramework("ApplicationServices"),
                .linkedFramework("AppKit"),
                .linkedFramework("CoreGraphics"),
                .linkedFramework("ImageIO"),
                .linkedFramework("ScreenCaptureKit"),
                .linkedFramework("Vision")
            ]
        )
    ]
)
