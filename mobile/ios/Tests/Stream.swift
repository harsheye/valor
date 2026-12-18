import AVFoundation
import Foundation

@main
struct StreamCheck {
  @MainActor static func main() async throws {
    let base = try ShareClient.address("127.0.0.1:" + CommandLine.arguments[1])
    let session = try await ShareClient.connect(base, user: "", password: "")
    let catalog = try await ShareClient.catalog(session)
    let media = catalog.items[0]
    let suite = UUID().uuidString
    let defaults = UserDefaults(suiteName: suite)!
    let root = FileManager.default.temporaryDirectory.appending(path: suite)
    defer {
      defaults.removePersistentDomain(forName: suite)
      try? FileManager.default.removeItem(at: root)
    }
    let store = OfflineStore(root: root)
    store.start(media, session: session)
    while store.progress[media.id] != nil { try await Task.sleep(for: .milliseconds(50)) }
    guard let stored = store.entries.first else {
      print(store.message as Any)
      exit(1)
    }
    let local = store.playable(stored)
    let history = History(defaults: defaults)
    history.save(local, 3)
    let restored = History(defaults: defaults)
    precondition(restored.pending == 1 && restored.position(media) == 3)
    await restored.sync(session, catalog.items)
    precondition(restored.pending == 0)
    defaults.removeObject(forKey: "valor.history.v2")
    let clean = History(defaults: defaults)
    await clean.sync(session, catalog.items, full: true)
    precondition(clean.position(local) == 3)
    clean.save(local, 0, completed: true)
    await clean.sync(session, catalog.items)
    precondition(clean.pending == 0 && clean.position(media) == 0)
    print("Offline video resume, relaunch, push, pull and completion passed")
    for (target, hls, start) in [
      (local, false, 0.0), (media, false, 0.0), (media, true, 0.0), (media, true, 2.0),
    ] {
      let url = try await session.playbackURL(target, hls: hls, start: start)
      precondition(url.isFileURL == (target.localFile != nil))
      let player = AVPlayer(url: url)
      let output = AVPlayerItemVideoOutput(pixelBufferAttributes: nil)
      player.currentItem?.add(output)
      player.isMuted = true
      for _ in 0..<80 {
        if player.currentItem?.status != .unknown { break }
        try await Task.sleep(for: .milliseconds(100))
      }
      player.play()
      for _ in 0..<200 {
        try await Task.sleep(for: .milliseconds(100))
        if player.currentTime().seconds > 0.4 { break }
        if player.currentItem?.status == .failed { break }
      }

      player.pause()
      guard player.currentTime().seconds > 0.4,
        output.hasNewPixelBuffer(forItemTime: player.currentTime())
      else {
        print(
          "Failed HLS=\(hls)", player.currentItem?.error as Any,
          player.reasonForWaitingToPlay as Any, player.currentItem?.status.rawValue as Any)
        exit(1)
      }
      print("AVPlayer advanced HLS=\(hls)", player.currentTime().seconds)
    }
  }
}
