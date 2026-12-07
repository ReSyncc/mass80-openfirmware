// testplayer: a side-effect-free "media app" to observe. Plays a locally generated silent WAV in a loop and
// publishes itself the public way any well-behaved macOS player does (MPNowPlayingInfoCenter +
// MPRemoteCommandCenter): title/artist/album, duration, elapsed, rate, artwork. Every remote command it
// receives (play, pause, toggle, next, previous, seek) is printed with a timestamp and acted on, so a probe
// on the other side can check that its commands arrive.
//
//   testplayer <silent.wav> [seconds-to-live]       (built by ./build.sh into ../build/testplayer/)

import AppKit
import AVFoundation
import MediaPlayer

setvbuf(stdout, nil, _IOLBF, 0)
let t0 = Date()
func log(_ s: String) { print(String(format: "[%7.3f] testplayer: ", Date().timeIntervalSince(t0)) + s) }

let args = CommandLine.arguments
guard args.count >= 2, let player = try? AVAudioPlayer(contentsOf: URL(fileURLWithPath: args[1])) else {
    log("usage: testplayer <file.wav> [seconds]"); exit(2)
}
let lifetime = args.count >= 3 ? Double(args[2]) ?? 120 : 120
player.numberOfLoops = -1
player.volume = 0 // the file is silent anyway

var track = 1
let duration = 180.0 // advertised track length; the audio file just loops underneath
var elapsedBase = 0.0 // elapsed at the last (re)start
var startedAt: Date? = nil

func elapsed() -> Double { min(duration, elapsedBase + (startedAt.map { Date().timeIntervalSince($0) } ?? 0)) }

func artwork(_ n: Int) -> MPMediaItemArtwork {
    let size = NSSize(width: 300, height: 300)
    let img = NSImage(size: size, flipped: false) { r in
        NSColor(calibratedHue: CGFloat(n % 6) / 6, saturation: 0.7, brightness: 0.8, alpha: 1).setFill()
        r.fill()
        let s = NSAttributedString(string: "\(n)", attributes: [.font: NSFont.boldSystemFont(ofSize: 160), .foregroundColor: NSColor.white])
        s.draw(at: NSPoint(x: 90, y: 50))
        return true
    }
    return MPMediaItemArtwork(boundsSize: size) { _ in img }
}

func publish(_ why: String) {
    let c = MPNowPlayingInfoCenter.default()
    c.nowPlayingInfo = [
        MPMediaItemPropertyTitle: "M80 Probe Track \(track)",
        MPMediaItemPropertyArtist: "Probe Artist",
        MPMediaItemPropertyAlbumTitle: "Probe Album",
        MPMediaItemPropertyPlaybackDuration: duration,
        MPNowPlayingInfoPropertyElapsedPlaybackTime: elapsed(),
        MPNowPlayingInfoPropertyPlaybackRate: player.isPlaying ? 1.0 : 0.0,
        MPNowPlayingInfoPropertyMediaType: MPNowPlayingInfoMediaType.audio.rawValue,
        MPMediaItemPropertyArtwork: artwork(track),
    ]
    c.playbackState = player.isPlaying ? .playing : .paused
    log("published (\(why)): track \(track), playing=\(player.isPlaying), elapsed=\(String(format: "%.1f", elapsed()))")
}

func play() { if !player.isPlaying { player.play(); startedAt = Date() } }
func pause() { if player.isPlaying { elapsedBase = elapsed(); startedAt = nil; player.pause() } }

let cc = MPRemoteCommandCenter.shared()
func handle(_ cmd: MPRemoteCommand, _ name: String, _ act: @escaping (MPRemoteCommandEvent) -> Void) {
    cmd.isEnabled = true
    cmd.addTarget { ev in log("COMMAND \(name)"); act(ev); publish(name); return .success }
}
handle(cc.playCommand, "play") { _ in play() }
handle(cc.pauseCommand, "pause") { _ in pause() }
handle(cc.togglePlayPauseCommand, "togglePlayPause") { _ in player.isPlaying ? pause() : play() }
handle(cc.nextTrackCommand, "nextTrack") { _ in track += 1; elapsedBase = 0; if startedAt != nil { startedAt = Date() } }
handle(cc.previousTrackCommand, "previousTrack") { _ in track = max(1, track - 1); elapsedBase = 0; if startedAt != nil { startedAt = Date() } }
handle(cc.changePlaybackPositionCommand, "changePlaybackPosition") { ev in
    if let e = ev as? MPChangePlaybackPositionCommandEvent { elapsedBase = e.positionTime; if startedAt != nil { startedAt = Date() } }
}

let app = NSApplication.shared
app.setActivationPolicy(.accessory) // no Dock icon, no menu bar, never takes focus
play()
publish("start")
DispatchQueue.main.asyncAfter(deadline: .now() + lifetime) { log("lifetime over, exiting"); exit(0) }
signal(SIGTERM, SIG_IGN)
let term = DispatchSource.makeSignalSource(signal: SIGTERM, queue: .main)
term.setEventHandler { log("SIGTERM, exiting"); exit(0) }
term.resume()
app.run()
