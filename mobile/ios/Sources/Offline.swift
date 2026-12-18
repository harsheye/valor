import AVFoundation
import Combine
import CryptoKit
import Foundation

struct StoredFile: Identifiable, Codable {
  let id: UUID
  let filename: String
  let media: Media
  let bytes: Int64
}

enum OfflineError: LocalizedError {
  case integrity, unsupported, denied, space
  var errorDescription: String? {
    switch self {
    case .integrity: return "The downloaded file failed verification. Retry the download."
    case .unsupported: return "This original format can’t play offline. Choose a compatible file."
    case .denied:
      return "The server declined this download. Check sharing permissions or refresh the library."
    case .space: return "Not enough space on this device."
    }
  }
}

private final class TransferProgress: NSObject, URLSessionDownloadDelegate, @unchecked Sendable {
  let update: @Sendable (Double) -> Void
  init(_ update: @escaping @Sendable (Double) -> Void) { self.update = update }
  func urlSession(
    _ session: URLSession, downloadTask: URLSessionDownloadTask,
    didFinishDownloadingTo location: URL
  ) {}
  func urlSession(
    _ session: URLSession, downloadTask: URLSessionDownloadTask, didWriteData bytesWritten: Int64,
    totalBytesWritten: Int64, totalBytesExpectedToWrite: Int64
  ) {
    if totalBytesExpectedToWrite > 0 {
      update(Double(totalBytesWritten) / Double(totalBytesExpectedToWrite))
    }
  }
  func urlSession(
    _ session: URLSession, task: URLSessionTask,
    willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
    completionHandler: @escaping (URLRequest?) -> Void
  ) { completionHandler(nil) }
}

enum OfflineFiles {
  static func download(
    _ item: Media, session: ShareSession, progress: @escaping @Sendable (Double) -> Void
  ) async throws -> URL {
    guard let url = session.stream(item, hls: false), !url.isFileURL else {
      throw OfflineError.denied
    }
    var request = URLRequest(url: url, timeoutInterval: 300)
    request.setValue("1", forHTTPHeaderField: "X-Valor-Offline")
    let (file, response) = try await ShareClient.network.download(
      for: request, delegate: TransferProgress(progress))
    do {
      guard let http = response as? HTTPURLResponse, http.statusCode == 200 else {
        throw OfflineError.denied
      }
      guard let etag = http.value(forHTTPHeaderField: "ETag") else { throw OfflineError.integrity }
      let input = try FileHandle(forReadingFrom: file)
      defer { try? input.close() }
      var hash = SHA256()
      while let bytes = try input.read(upToCount: 512 * 1024), !bytes.isEmpty {
        try Task.checkCancellation()
        hash.update(data: bytes)
      }
      let digest = hash.finalize().map { String(format: "%02x", $0) }.joined()
      guard etag == "\"" + digest + "\"" else { throw OfflineError.integrity }
      return file
    } catch {
      try? FileManager.default.removeItem(at: file)
      throw error
    }
  }

  static func prepare(_ url: URL, root: URL, remote: Media?) async throws -> StoredFile {
    let fm = FileManager.default
    let access = url.startAccessingSecurityScopedResource()
    defer { if access { url.stopAccessingSecurityScopedResource() } }
    let attrs = try url.resourceValues(forKeys: [
      .fileSizeKey, .isRegularFileKey, .isSymbolicLinkKey,
    ])
    guard attrs.isRegularFile == true, attrs.isSymbolicLink != true, let size = attrs.fileSize,
      size > 0
    else { throw OfflineError.unsupported }
    let id = UUID()
    let ext = (remote?.container ?? url.pathExtension).lowercased()
    guard !ext.isEmpty, ext.count <= 10, ext.allSatisfy({ $0.isLetter || $0.isNumber }) else {
      throw OfflineError.unsupported
    }
    try fm.createDirectory(at: root, withIntermediateDirectories: true)
    let dest = root.appending(path: id.uuidString + "." + ext)
    do {
      if remote != nil {
        try fm.moveItem(at: url, to: dest)
      } else {
        if let free = try? root.resourceValues(forKeys: [.volumeAvailableCapacityKey])
          .volumeAvailableCapacity, free < size
        {
          throw OfflineError.space
        }
        try fm.copyItem(at: url, to: dest)
      }
      try Task.checkCancellation()
      let asset = AVURLAsset(url: dest)
      guard try await asset.load(.isPlayable) else { throw OfflineError.unsupported }
      let video = try await asset.loadTracks(withMediaType: .video)
      let audio = try await asset.loadTracks(withMediaType: .audio)
      guard !video.isEmpty || !audio.isEmpty else { throw OfflineError.unsupported }
      var media: Media
      if var item = remote {
        item.stream_path = ""
        item.thumb_path = ""
        item.direct_stream_path = nil
        item.hls_stream_path = nil
        item.detail_path = nil
        item.localFile = nil
        media = item
        var location = dest
        var flags = URLResourceValues()
        flags.isExcludedFromBackup = true
        try location.setResourceValues(flags)
      } else {
        let duration = try await asset.load(.duration).seconds
        let values: [String: Any] = [
          "title": url.deletingPathExtension().lastPathComponent,
          "fingerprint": "import-" + id.uuidString, "folder": "On this device",
          "kind": video.isEmpty ? "music" : "Video", "container": ext,
          "duration_secs": duration.isFinite ? duration : 0, "position_secs": 0, "completed": false,
          "stream_path": "", "thumb_path": "",
        ]
        media = try JSONDecoder().decode(
          Media.self, from: JSONSerialization.data(withJSONObject: values))
      }
      try Task.checkCancellation()
      return StoredFile(id: id, filename: dest.lastPathComponent, media: media, bytes: Int64(size))
    } catch {
      try? fm.removeItem(at: dest)
      throw error
    }
  }
}

@MainActor final class OfflineStore: ObservableObject {
  @Published private(set) var entries: [StoredFile] = []
  @Published var progress: [String: Double] = [:]
  @Published var message: String?
  @Published var importing = false
  private var jobs: [String: Task<Void, Never>] = [:]
  let root: URL
  private var index: URL { root.appending(path: "library.json") }
  init(root: URL = URL.applicationSupportDirectory.appending(path: "ValorOffline")) {
    self.root = root
    if FileManager.default.fileExists(atPath: index.path) {
      do {
        entries = try JSONDecoder().decode([StoredFile].self, from: Data(contentsOf: index)).filter
        {
          $0.filename == ($0.filename as NSString).lastPathComponent
            && FileManager.default.fileExists(atPath: root.appending(path: $0.filename).path)
        }
      } catch {
        message = "Couldn’t read the offline library."
        locked = true
      }
    }
  }
  private var locked = false
  func playable(_ file: StoredFile) -> Media {
    var item = file.media
    item.localFile = root.appending(path: file.filename)
    return item
  }
  private func write(_ files: [StoredFile]) throws {
    guard !locked else { throw CocoaError(.fileReadCorruptFile) }
    try JSONEncoder().encode(files).write(to: index, options: .atomic)
    entries = files
  }
  private func insert(_ file: StoredFile) throws {
    do { try write([file] + entries) } catch {
      try? FileManager.default.removeItem(at: root.appending(path: file.filename))
      throw error
    }
  }
  func remove(_ file: StoredFile) {
    let fm = FileManager.default
    let url = root.appending(path: file.filename)
    do {
      let old = entries
      try write(entries.filter { $0.id != file.id })
      do { if fm.fileExists(atPath: url.path) { try fm.removeItem(at: url) } } catch {
        try write(old)
        throw error
      }
    } catch { message = error.localizedDescription }
  }
  func importFiles(_ urls: [URL]) async {
    guard !importing else { return }
    importing = true
    defer { importing = false }
    for url in urls {
      do { try insert(try await OfflineFiles.prepare(url, root: root, remote: nil)) } catch {
        message = url.lastPathComponent + " · " + error.localizedDescription
      }
    }
  }
  func localCopy(_ item: Media) -> URL? {
    guard
      let file = entries.first(where: { $0.media.id == item.id && $0.media.origin == item.origin })
    else { return nil }
    let url = root.appending(path: file.filename)
    return FileManager.default.fileExists(atPath: url.path) ? url : nil
  }
  func saved(_ item: Media) -> Bool {
    entries.contains { $0.media.id == item.id && $0.media.origin == item.origin }
  }
  func cancel(_ id: String) { jobs[id]?.cancel() }
  func start(_ item: Media, session: ShareSession) {
    guard !saved(item), jobs[item.id] == nil else { return }
    guard jobs.count < 2 else {
      message = "Two downloads are running. Wait for one to finish."
      return
    }
    progress[item.id] = 0
    jobs[item.id] = Task { [self] in
      defer {
        jobs[item.id] = nil
        progress[item.id] = nil
      }
      do {
        let file = try await OfflineFiles.download(item, session: session) { [weak self] value in
          Task { @MainActor in if self?.jobs[item.id] != nil { self?.progress[item.id] = value } }
        }
        defer { try? FileManager.default.removeItem(at: file) }
        try insert(try await OfflineFiles.prepare(file, root: root, remote: item))
      } catch { if !Task.isCancelled { message = error.localizedDescription } }
    }
  }
}
