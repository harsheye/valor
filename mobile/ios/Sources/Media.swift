import Foundation

typealias Media = Catalog.Item

extension Media {
  var series: String? {
    guard kind == "Episode" || media_kind == "Series" else { return nil }
    return series_name.flatMap { $0.isEmpty ? nil : $0 } ?? title
  }
  var episodeLabel: String {
    "S\(season_number ?? 1) · E\(episode_number.map(String.init) ?? "–")"
  }
  var subtitle: String {
    if series != nil { return episodeLabel }
    return [
      year.map(String.init), duration_secs > 0 ? "\(Int(duration_secs/60)) min" : nil,
      height.map { "\($0)p" },
    ].compactMap { $0 }.joined(separator: "  ·  ")
  }
  var groupID: String {
    if let series { return "series:\(series.lowercased())" }
    return id
  }
  var preferHLS: Bool {
    guard hls_stream_path != nil, kind != "music" else { return false }
    return !["mp4", "mov", "m4v"].contains(container?.lowercased() ?? "")
      || !["h264", "hevc", "avc1", "h265"].contains(video_codec?.lowercased() ?? "h264")
      || !["aac", "ac3", "eac3", "mp3", "alac"].contains(audio_codec?.lowercased() ?? "aac")
  }
}

struct Shelf: Identifiable {
  let id: String
  let entries: [Media]
  var first: Media { entries[0] }
  var title: String { first.series ?? first.title }
  var category: String {
    first.series != nil
      ? "Series" : first.kind == "music" ? "Music" : first.kind == "Movie" ? "Movies" : "Videos"
  }
  static func group(_ items: [Media]) -> [Shelf] {
    Dictionary(grouping: items, by: \.groupID).map { key, items in
      Shelf(
        id: key,
        entries: items.sorted {
          ($0.season_number ?? 1, $0.episode_number ?? 0, $0.title) < (
            $1.season_number ?? 1, $1.episode_number ?? 0, $1.title
          )
        })
    }.sorted { $0.title.localizedStandardCompare($1.title) == .orderedAscending }
  }
}

struct MediaDetail: Decodable {
  struct Track: Decodable { let language, title, codec: String? }
  let audio_tracks, subtitle_tracks: [Track]
  let size_bytes: Int64
  let video_codec, audio_codec: String?
}

extension ShareSession {
  // Signed paths carry their own authorization. Never forward a session token to a media URL.
  func resource(_ path: String?, route: String) -> URL? {
    guard let path, path.hasPrefix("/api/valor/\(route)/"),
      let url = URL(string: path, relativeTo: base)?.absoluteURL,
      url.host == base.host, url.port == base.port, url.scheme == base.scheme,
      url.standardized.path.hasPrefix("/api/valor/\(route)/")
    else { return nil }
    return url
  }
  func stream(_ media: Media, hls: Bool) -> URL? {
    if let file = media.localFile { return file }
    if hls {
      return resource(media.hls_stream_path, route: "stream")?.appending(queryItems: [
        URLQueryItem(name: "client", value: "avplayer")
      ])
    }
    return resource(media.direct_stream_path ?? media.stream_path, route: "stream")
  }
  func detail(_ media: Media) async throws -> MediaDetail {
    guard let url = resource(media.detail_path, route: "detail") else { throw ShareError.invalid }
    let (data, response) = try await URLSession.shared.data(from: url)
    guard (response as? HTTPURLResponse)?.statusCode == 200 else { throw ShareError.invalid }
    return try JSONDecoder().decode(MediaDetail.self, from: data)
  }
}

extension ShareSession {
  // Resolve the Share redirect before AVPlayer probes the extensionless stream with HEAD.
  func playbackURL(_ media: Media, hls: Bool, start: Double = 0) async throws -> URL {
    guard let url = stream(media, hls: hls) else { throw ShareError.invalid }
    guard hls else { return url }
    let target =
      start > 0 ? url.appending(queryItems: [URLQueryItem(name: "t", value: String(start))]) : url
    var request = URLRequest(url: target, timeoutInterval: 35)
    request.setValue("bytes=0-1", forHTTPHeaderField: "Range")
    let (_, response) = try await ShareClient.network.bytes(for: request)
    guard let http = response as? HTTPURLResponse, http.statusCode == 302,
      let path = http.value(forHTTPHeaderField: "Location"),
      let playlist = resource(path, route: "hls"), playlist.pathExtension == "m3u8"
    else { throw ShareError.invalid }
    return playlist
  }
}
