import Foundation

// Uses the loopback fixture in valor_share.rs, never a user's server.
@main
struct Smoke {
  static func main() async throws {
    for input in [
      "https://example.org", "8.8.8.8", "192.168.1.2:0", "10.0.0.1/path", "name.local@evil.local",
      "10.0.0.1:65536",
    ] {
      precondition((try? ShareClient.address(input)) == nil)
    }
    let local = try ShareClient.address("Mac.local")
    precondition(local.port == 9472)
    let url = try ShareClient.address("127.0.0.1:19474")
    do {
      _ = try await ShareClient.connect(url, user: "bob", password: "wrong")
      fatalError("Unexpected login")
    } catch ShareError.denied {}
    let login = try await ShareClient.connect(url, user: "bob", password: "hunter2!secret")
    let restored = try JSONDecoder().decode(ShareSession.self, from: JSONEncoder().encode(login))
    let catalog = try await ShareClient.catalog(restored)
    precondition(catalog.server_name == "CryptoValor" && catalog.items.map(\.id) == ["fp_e2ee"])
    let item = catalog.items[0]
    let device = UUID().uuidString
    let checkpoint = WatchMark(
      seconds: 7, completed: false, modified: Int64(Date().timeIntervalSince1970 * 1000))
    let saved = try await ShareClient.progress(
      restored, device: device, ids: [item.id], updates: [item.id: checkpoint])
    precondition(saved[item.id] == checkpoint)
    let second = try await ShareClient.connect(url, user: "bob", password: "hunter2!secret")
    let synced = try await ShareClient.progress(
      second, device: UUID().uuidString, ids: [item.id], updates: [:])
    precondition(synced[item.id] == checkpoint)
    do {
      _ = try await ShareClient.progress(
        ShareSession(base: url, token: restored.token, key: Data(repeating: 0, count: 32)),
        device: device, ids: [item.id], updates: [:])
      fatalError("Invalid session key accepted")
    } catch ShareError.denied {}
    let episodes = try JSONDecoder().decode(
      [Media].self,
      from: JSONSerialization.data(
        withJSONObject: [(2, 1), (1, 2), (1, 1)].map { season, number -> [String: Any] in
          [
            "fingerprint": "s\(season)e\(number)", "title": "Episode", "series_name": "Test",
            "kind": "Episode",
            "duration_secs": 100, "completed": false, "position_secs": 0,
            "stream_path": item.stream_path,
            "thumb_path": item.thumb_path, "season_number": season, "episode_number": number,
            "container": "mkv", "hls_stream_path": "/api/valor/stream/f?st=test&quality=auto",
          ]
        }))
    let groups = Shelf.group(episodes)
    precondition(groups.count == 1 && groups[0].entries.map(\.id) == ["s1e1", "s1e2", "s2e1"])
    precondition(episodes[0].preferHLS)
    precondition(
      restored.stream(episodes[0], hls: true)?.query == "st=test&quality=auto&client=avplayer")
    precondition(restored.resource("https://example.org/file", route: "stream") == nil)
    let detail = try await restored.detail(item)
    precondition(detail.size_bytes > 0)
    var request = URLRequest(url: restored.stream(item, hls: false)!)
    request.setValue("bytes=0-8", forHTTPHeaderField: "Range")
    let (bytes, response) = try await URLSession.shared.data(for: request)
    precondition(
      (response as? HTTPURLResponse)?.statusCode == 206 && bytes == Data("ENCRYPTED".utf8))
    do {
      _ = try await ShareClient.catalog(ShareSession(base: url, token: "invalid", key: login.key))
      fatalError("Unexpected session")
    } catch ShareError.denied {}
    print("Swift client round trip passed")
  }
}
