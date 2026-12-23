import AVFoundation
import ImageIO

// Stands in for ffprobe, which takes very long to install on some Macs. Prints
// the streams of the last argument the way the trials ask for them. With
// "-frame out.png" in front, it saves the first picture.
let arguments = CommandLine.arguments
let asset = AVURLAsset(url: URL(fileURLWithPath: arguments.last!))

func fail(_ text: String) -> Never {
    FileHandle.standardError.write((text + "\n").data(using: .utf8)!)
    exit(1)
}

do {
    if arguments.count == 4 && arguments[1] == "-frame" {
        let (image, _) = try await AVAssetImageGenerator(asset: asset).image(at: .zero)
        let to = CGImageDestinationCreateWithURL(URL(fileURLWithPath: arguments[2]) as CFURL, "public.png" as CFString, 1, nil)!
        CGImageDestinationAddImage(to, image, nil)
        exit(CGImageDestinationFinalize(to) ? 0 : 1)
    }
    let tracks = try await asset.load(.tracks)
    if tracks.isEmpty { fail("no streams") }
    for track in tracks {
        let (formats, size, range) = try await track.load(.formatDescriptions, .naturalSize, .timeRange)
        let seconds = String(format: "%.6f", range.duration.seconds)
        switch formats.first.map({ CMFormatDescriptionGetMediaSubType($0) }) {
        case kCMVideoCodecType_H264: print("h264,\(Int(size.width)),\(Int(size.height)),\(seconds)")
        case kAudioFormatMPEG4AAC: print("aac,\(seconds)")
        default: print("other,\(seconds)")
        }
    }
} catch {
    fail("\(error)")
}
