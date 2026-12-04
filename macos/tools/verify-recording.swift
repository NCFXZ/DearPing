// Read-only validation of a completed native flow recording. No screen access.
// Build: xcrun swiftc -parse-as-library -module-cache-path /private/tmp/dearping-recording-cache macos/tools/verify-recording.swift -o /private/tmp/dearping-verify-recording
// Run: /private/tmp/dearping-verify-recording release-artifacts/macos-flow-review/{plain,notch,capsule}
import Foundation
import CoreGraphics
import ImageIO
import AVFoundation

struct VerificationFailure: Error, CustomStringConvertible {
    let description: String
    init(_ description: String) { self.description = description }
}

func require(_ condition: Bool, _ message: String) throws {
    if !condition { throw VerificationFailure(message) }
}

func dictionary(_ url: URL) throws -> [String: Any] {
    guard let value = try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any] else {
        throw VerificationFailure("Expected JSON object: \(url.lastPathComponent)")
    }
    return value
}

struct FlowFrame: Decodable {
    let t: Double
    let phase: Int
    let mode: String
    let hover: String
    let input: String
    let id: String
    let shellOpacity: Double
    let compactOpacity: Double
}

struct GifInfo {
    let frames: Int
    let width: Int
    let height: Int
    let duration: Double
}

func inspectGif(_ url: URL) throws -> GifInfo {
    guard let source = CGImageSourceCreateWithURL(url as CFURL, nil) else {
        throw VerificationFailure("Cannot open \(url.lastPathComponent)")
    }
    let count = CGImageSourceGetCount(source)
    try require(count >= 150, "GIF has only \(count) frames; expected a complete native flow")
    var duration = 0.0, width = 0, height = 0
    for index in 0..<count {
        try autoreleasepool {
            guard let image = CGImageSourceCreateImageAtIndex(source, index, nil),
                  let properties = CGImageSourceCopyPropertiesAtIndex(source, index, nil) as? [String: Any],
                  let gif = properties[kCGImagePropertyGIFDictionary as String] as? [String: Any] else {
                throw VerificationFailure("GIF frame \(index) did not decode")
            }
            if index == 0 { width = image.width; height = image.height }
            try require(image.width == width && image.height == height, "GIF frame \(index) changed canvas dimensions")
            let unclamped = (gif[kCGImagePropertyGIFUnclampedDelayTime as String] as? NSNumber)?.doubleValue ?? 0
            let delay = unclamped > 0 ? unclamped : (gif[kCGImagePropertyGIFDelayTime as String] as? NSNumber)?.doubleValue ?? 0
            try require(delay.isFinite && delay > 0, "GIF frame \(index) has no positive duration")
            duration += delay
        }
    }
    try require(duration >= 10, "GIF duration \(duration)s does not contain the full flow")
    return GifInfo(frames: count, width: width, height: height, duration: duration)
}

func inspectOpaquePng(_ url: URL, gif: GifInfo) throws -> [String: Any] {
    guard let source = CGImageSourceCreateWithURL(url as CFURL, nil),
          let image = CGImageSourceCreateImageAtIndex(source, 0, nil),
          let colorSpace = CGColorSpace(name: CGColorSpace.sRGB) else {
        throw VerificationFailure("Cannot decode hover-preview-marked.png")
    }
    try require(image.width == gif.width && image.height == gif.height, "Hover PNG and GIF canvas dimensions differ")
    let width = image.width, height = image.height
    var pixels = [UInt8](repeating: 0, count: width * height * 4)
    var minimum = UInt8.max, borderMinimum = UInt8.max, nonOpaque = 0
    try pixels.withUnsafeMutableBytes { buffer in
        guard let context = CGContext(data: buffer.baseAddress, width: width, height: height,
            bitsPerComponent: 8, bytesPerRow: width * 4, space: colorSpace,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue) else {
            throw VerificationFailure("Cannot allocate hover PNG pixel decoder")
        }
        context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
        let bytes = buffer.bindMemory(to: UInt8.self)
        for y in 0..<height { for x in 0..<width {
            let alpha = bytes[(y * width + x) * 4 + 3]
            minimum = min(minimum, alpha)
            if x == 0 || y == 0 || x == width - 1 || y == height - 1 { borderMinimum = min(borderMinimum, alpha) }
            if alpha != 255 { nonOpaque += 1 }
        } }
    }
    try require(minimum == 255, "Hover PNG has \(nonOpaque) non-opaque pixels (minimum alpha \(minimum), border \(borderMinimum))")
    return ["width": width, "height": height, "minimum_alpha": minimum,
        "minimum_border_alpha": borderMinimum, "non_opaque_pixels": nonOpaque]
}

func inspectMovie(_ url: URL, gif: GifInfo) async throws -> [String: Any] {
    let asset = AVURLAsset(url: url)
    let tracks = try await asset.loadTracks(withMediaType: .video)
    try require(tracks.count == 1, "MP4 must contain one video track")
    guard let track = tracks.first else { throw VerificationFailure("MP4 has no video track") }
    let naturalSize = try await track.load(.naturalSize)
    let transform = try await track.load(.preferredTransform)
    let display = CGRect(origin: .zero, size: naturalSize).applying(transform)
    let width = Int(abs(display.width).rounded()), height = Int(abs(display.height).rounded())
    let time = try await asset.load(.duration)
    let duration = time.seconds
    try require(width == gif.width && height == gif.height, "MP4 \(width)×\(height) does not match GIF \(gif.width)×\(gif.height)")
    try require(duration.isFinite && duration >= 10, "MP4 duration is invalid or incomplete: \(duration)s")
    try require(abs(duration - gif.duration) <= max(0.5, gif.duration * 0.05), "GIF and MP4 durations differ: \(gif.duration)s / \(duration)s")
    let fps = try await track.load(.nominalFrameRate)
    return ["width": width, "height": height, "duration_seconds": duration, "nominal_fps": fps]
}

func inspectLifecycle(_ url: URL, report: [String: Any], gif: GifInfo) throws -> [String: Any] {
    let frames = try JSONDecoder().decode([FlowFrame].self, from: Data(contentsOf: url))
    try require(frames.count == gif.frames, "Flow JSON has \(frames.count) samples for \(gif.frames) GIF frames")
    for (index, frame) in frames.enumerated() {
        try require(frame.t.isFinite, "Non-finite timestamp at frame \(index)")
        if index > 0 { try require(frame.t > frames[index - 1].t, "Non-increasing timestamp at frame \(index)") }
        if !frame.id.isEmpty {
            try require(frame.shellOpacity.isFinite && abs(frame.shellOpacity - 1) <= 0.001,
                "Black shell opacity is \(frame.shellOpacity) at frame \(index), phase \(frame.phase)")
        }
        if frame.mode == "closing" {
            try require(frame.compactOpacity.isFinite && frame.compactOpacity <= 0.01,
                "Closing resurrected compact labels at frame \(index)")
        }
    }
    let hover = frames.filter { $0.phase == 2 }
    guard let firstHover = hover.first, let lastHover = hover.last else { throw VerificationFailure("Missing first real hover phase") }
    let hoverDuration = lastHover.t - firstHover.t
    try require(hoverDuration >= 2, "Recorded hover lasted only \(hoverDuration)s")
    for frame in hover {
        try require(frame.mode == "compact", "Hover opened full content without a click")
        if frame.t - firstHover.t >= 0.4 {
            try require(frame.hover == "preview" && frame.input == "native", "Settled hover did not retain native preview input")
        }
    }
    let held = report["real_hover_held_two_seconds"] as? [String: Any]
    try require(((held?["seconds"] as? NSNumber)?.doubleValue ?? 0) >= 2, "Native host did not confirm a two-second hover")
    let leave = frames.filter { $0.phase == 9 }
    guard let firstLeave = leave.first, let lastLeave = leave.last else { throw VerificationFailure("Missing mouse-leave hold phase") }
    try require(lastLeave.t - firstLeave.t >= 0.8, "Mouse-leave hold was too short to verify")
    try require(leave.allSatisfy { $0.mode == "expanded" && $0.id == lastHover.id }, "Mouse leave collapsed or replaced the expanded message")
    try require((report["mouse_leave_keeps_expanded"] as? NSNumber)?.boolValue == true, "Native host did not confirm mouse-leave persistence")
    let closing = frames.filter { $0.phase == 7 && $0.mode == "closing" }
    try require(closing.count >= 2, "Dismissal transition was not sampled")
    if let started = closing.first {
        try require(frames.filter { $0.t >= started.t }.allSatisfy { $0.mode == "closing" && $0.compactOpacity <= 0.01 },
            "Dismissal returned to a compact/expanded presentation")
    }
    try require((report["acknowledged"] as? NSNumber)?.boolValue == true, "Native acknowledge did not complete")
    return ["samples": frames.count, "native_hover_seconds": hoverDuration,
        "mouse_leave_hold_seconds": lastLeave.t - firstLeave.t, "active_notification_shell_opacity": 1,
        "dismissal_samples": closing.count, "compact_labels_during_close": false]
}

func verify(_ directory: URL) async throws -> [String: Any] {
    let report = try dictionary(directory.appendingPathComponent("native-host.json"))
    try require((report["passed"] as? NSNumber)?.boolValue == true,
        "Native host failed: \(report["failure"] ?? "missing passed flag")")
    let gif = try inspectGif(directory.appendingPathComponent("full-flow.gif"))
    let png = try inspectOpaquePng(directory.appendingPathComponent("hover-preview-marked.png"), gif: gif)
    let movie = try await inspectMovie(directory.appendingPathComponent("full-flow.mp4"), gif: gif)
    let lifecycle = try inspectLifecycle(directory.appendingPathComponent("flow-frames.json"), report: report, gif: gif)
    return ["directory": directory.path, "passed": true,
        "gif": ["frames": gif.frames, "width": gif.width, "height": gif.height, "duration_seconds": gif.duration],
        "mp4": movie, "hover_png": png, "lifecycle": lifecycle]
}

@main
struct RecordingVerifier {
    static func main() async {
        let arguments = Array(CommandLine.arguments.dropFirst())
        if arguments.isEmpty || arguments == ["--help"] {
            print("Usage: dearping-verify-recording <native-flow-case-directory> [more-case-directories...]")
            exit(arguments.isEmpty ? 2 : 0)
        }
        var failed = false
        for path in arguments {
            let directory = URL(fileURLWithPath: path, isDirectory: true).standardizedFileURL
            do {
                let result = try await verify(directory)
                let data = try JSONSerialization.data(withJSONObject: result, options: [.prettyPrinted, .sortedKeys])
                print(String(decoding: data, as: UTF8.self))
            } catch {
                failed = true
                FileHandle.standardError.write(Data("\(directory.path): FAIL: \(error)\n".utf8))
            }
        }
        exit(failed ? 1 : 0)
    }
}
