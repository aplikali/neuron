// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "Neuron",
    platforms: [.macOS(.v15)],
    products: [
        .executable(name: "neuron-stick", targets: ["neuron-stick"]),
    ],
    targets: [
        // Driverless Xbox 360 (XInput) USB interface reader, via IOUSBHost (Objective-C: the API is refined-for-Swift only).
        .target(
            name: "XInputUSB",
            linkerSettings: [.linkedFramework("IOUSBHost"), .linkedFramework("IOKit")]
        ),
        // Pure mapping logic + output sinks. No USB dependency, so it is unit-testable.
        .target(name: "NeuronCore"),
        .executableTarget(
            name: "neuron-stick",
            dependencies: ["XInputUSB", "NeuronCore"],
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
        .testTarget(name: "NeuronCoreTests", dependencies: ["NeuronCore"]),
    ]
)
