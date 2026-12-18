import Foundation

@main
struct MusicSmoke {
  @MainActor static func main() async throws {
    let url = try ShareClient.address("127.0.0.1:" + CommandLine.arguments[1])
    let session = try await ShareClient.connect(url, user: "", password: "")
    let catalog = try await ShareClient.catalog(session)
    let deck = MusicDeck()
    deck.configure(session, catalog.items)
    defer {
      deck.stop()
      UserDefaults.standard.removeObject(forKey: "valor.music.v1." + url.absoluteString)
    }
    precondition(deck.songs.count == 3)
    let a = deck.songs[0]
    let b = deck.songs[1]
    let root = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: root) }
    let files = OfflineStore(root: root)
    files.start(a, session: session)
    while files.progress[a.id] != nil { try await Task.sleep(for: .milliseconds(50)) }
    guard let stored = files.entries.first else {
      print("Download failed", files.message as Any)
      exit(1)
    }
    let copy = files.playable(stored)
    precondition(copy.stream_path.isEmpty && copy.localFile!.isFileURL)
    await files.importFiles([copy.localFile!])
    let fresh = OfflineStore(root: root)
    precondition(fresh.entries.count == 2)
    fresh.remove(stored)
    precondition(
      fresh.entries.count == 1
        && FileManager.default.fileExists(atPath: fresh.playable(fresh.entries[0]).localFile!.path))
    let local = fresh.playable(fresh.entries[0])
    precondition(local.origin == nil)
    let offlineDeck = MusicDeck()
    offlineDeck.play([local])
    for _ in 0..<40 {
      try await Task.sleep(for: .milliseconds(100))
      if offlineDeck.time > 0.1 { break }
    }
    precondition(offlineDeck.time > 0)
    offlineDeck.stop()
    let device = UUID().uuidString
    let mark = WatchMark(
      seconds: 1, completed: false, modified: Int64(Date().timeIntervalSince1970 * 1000))
    let reply = try await ShareClient.progress(
      session, device: device, ids: [a.id, "missing"], updates: [a.id: mark, "missing": mark])
    precondition(reply == [a.id: mark])
    let older = WatchMark(seconds: 0, completed: true, modified: mark.modified - 1000)
    let merged = try await ShareClient.progress(
      session, device: device, ids: [a.id], updates: [a.id: older])
    precondition(merged[a.id] == mark)
    print("Download, import, storage and progress merge passed")
    deck.create("Example", adding: a)
    deck.toggle(b, in: deck.lists.last!)
    deck.toggle(a, in: deck.favourite!)
    let restored = MusicDeck()
    restored.configure(session, catalog.items)
    precondition(restored.tracks(restored.lists.last!) == [a, b])
    precondition(restored.favourite?.ids == [a.id])
    deck.play([a, b])
    deck.enqueue(a, next: true)
    deck.move(IndexSet(integer: 0), to: 2)
    precondition(deck.index == 1)
    deck.remove(0)
    precondition(deck.index == 0 && deck.queue.count == 2)
    for _ in 0..<120 {
      try await Task.sleep(for: .milliseconds(100))
      if deck.index == 1 && deck.time > 0.1 { break }
      if let error = deck.error {
        print(error)
        exit(1)
      }
    }
    guard deck.index == 1 && deck.time > 0 else {
      print("Queue did not advance", deck.index, deck.time)
      exit(1)
    }
    deck.pause()
    precondition(!deck.active)
    deck.resume()
    precondition(deck.active)
    deck.repeatMode = 1
    deck.next()
    precondition(deck.index == 0)
    deck.play([deck.songs[2]])
    for _ in 0..<100 {
      try await Task.sleep(for: .milliseconds(100))
      if deck.time > 0.1 || deck.error != nil { break }
    }
    guard !deck.canSeek, deck.time > 0.1 else {
      print("AAC failed", deck.error as Any, deck.time)
      exit(1)
    }
    deck.configure(session, [])
    precondition(deck.current == nil && !deck.active)
    print("Music playback, queue and playlist checks passed")
  }
}
