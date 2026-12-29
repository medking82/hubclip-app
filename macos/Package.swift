// swift-tools-version: 6.0
import PackageDescription

// Build with build.sh: it generates Generated/ from the Rust library first.
let package = Package(
    name: "HubClip",
    platforms: [.macOS(.v14)],
    targets: [
        .systemLibrary(name: "hubclip_ffiFFI", path: "Generated/hubclip_ffiFFI"),
        .target(
            name: "HubClipCore",
            dependencies: ["hubclip_ffiFFI"],
            path: "Generated/HubClipCore",
            linkerSettings: ["CoreFoundation", "IOKit", "Security"].map { .linkedFramework($0) }
        ),
        .executableTarget(name: "HubClip", dependencies: ["HubClipCore"]),
        .testTarget(name: "HubClipTests", dependencies: ["HubClip"]),
    ],
    swiftLanguageModes: [.v6]
)
