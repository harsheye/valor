import AVFoundation
import Combine
import Foundation

#if os(iOS)
  import MediaPlayer
#endif

struct Playlist: Codable, Identifiable {
  var id = UUID()
  var name: String
  var ids: [String] = []
}

struct QueueEntry: Identifiable {
  let id = UUID()
  var track: Media
}

@MainActor final class MusicDeck: ObservableObject {
  @Published private(set) var songs: [Media] = []
  @Published private(set) var lists: [Playlist] = []
  @Published private(set) var queue: [QueueEntry] = []
  @Published private(set) var index = 0
  @Published private(set) var active = false
  @Published private(set) var loading = false
  @Published private(set) var error: String?
  @Published var expanded = false
  @Published var repeatMode = 0
  private var session: ShareSession?
  private var storageKey = ""
  private let player = AVPlayer()
  private var observers = Set<AnyCancellable>()
  private var usingAAC = false
  private var byID: [String: Media] = [:]
  var current: Media? { queue.indices.contains(index) ? queue[index].track : nil }
  var time: Double {
    let t = player.currentTime().seconds
    return t.isFinite ? max(0, t) : 0
  }
  var duration: Double {
    let d = player.currentItem?.duration.seconds ?? 0
    return d.isFinite && d > 0 ? d : current?.duration_secs ?? 0
  }
  var canSeek: Bool { !usingAAC && duration > 0 }
  var favourite: Playlist? { lists.first }

  func configure(_ session: ShareSession, _ items: [Media]) {
    self.session = session
    let key = "valor.music.v1." + session.base.absoluteString
    if key != storageKey {
      if current?.localFile == nil { stop() }
      storageKey = key
      if let data = UserDefaults.standard.data(forKey: key),
        let saved = try? JSONDecoder().decode([Playlist].self, from: data), !saved.isEmpty
      {
        lists = saved
      } else {
        lists = [Playlist(name: "Favourites")]
      }
    }
    songs = items.filter { $0.kind == "music" }.sorted {
      $0.title.localizedStandardCompare($1.title) == .orderedAscending
    }
    byID = Dictionary(songs.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
    if !queue.isEmpty {
      let selected = queue[index].id
      let fresh = queue.compactMap { entry -> QueueEntry? in
        if entry.track.localFile != nil { return entry }
        guard let track = byID[entry.track.id] else { return nil }
        var copy = entry
        copy.track = track
        return copy
      }
      guard let i = fresh.firstIndex(where: { $0.id == selected }) else {
        stop()
        return
      }
      queue = fresh
      index = i
    }
  }
  func tracks(_ list: Playlist) -> [Media] { list.ids.compactMap { byID[$0] } }
  private func persist() {
    UserDefaults.standard.set(try? JSONEncoder().encode(lists), forKey: storageKey)
  }
  func create(_ name: String, adding: Media? = nil) {
    let title = name.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !title.isEmpty else { return }
    lists.append(Playlist(name: title, ids: adding.map { [$0.id] } ?? []))
    persist()
  }
  func delete(_ list: Playlist) {
    guard list.id != favourite?.id else { return }
    lists.removeAll { $0.id == list.id }
    persist()
  }
  func toggle(_ track: Media, in list: Playlist) {
    guard let i = lists.firstIndex(where: { $0.id == list.id }) else { return }
    if lists[i].ids.contains(track.id) {
      lists[i].ids.removeAll { $0 == track.id }
    } else {
      lists[i].ids.append(track.id)
    }
    persist()
  }
  func play(_ tracks: [Media], at i: Int = 0) {
    guard tracks.indices.contains(i) else { return }
    queue = tracks.map { QueueEntry(track: $0) }
    select(i)
  }
  func enqueue(_ item: Media, next: Bool) {
    if queue.isEmpty {
      play([item])
      return
    }
    queue.insert(QueueEntry(track: item), at: next ? index + 1 : queue.count)
  }
  func move(_ offsets: IndexSet, to dest: Int) {
    let selected = queue[index].id
    let moving = offsets.map { queue[$0] }
    for i in offsets.reversed() { queue.remove(at: i) }
    queue.insert(contentsOf: moving, at: dest - offsets.filter { $0 < dest }.count)
    index = queue.firstIndex { $0.id == selected } ?? 0
  }
  func remove(_ i: Int) {
    guard queue.indices.contains(i) else { return }
    queue.remove(at: i)
    if queue.isEmpty {
      stop()
    } else if i == index {
      select(min(i, queue.count - 1))
    } else if i < index {
      index -= 1
    }
  }
  func shuffle() {
    guard index + 1 < queue.count else { return }
    queue[(index + 1)...].shuffle()
  }
  func previous() { if time > 3 && canSeek { seek(0) } else { select(max(0, index - 1)) } }
  func next(ended: Bool = false) {
    if ended && repeatMode == 2 {
      select(index)
    } else if index + 1 < queue.count {
      select(index + 1)
    } else if repeatMode == 1 {
      select(0)
    } else {
      pause()
      player.seek(to: .zero)
    }
  }
  func select(_ i: Int) {
    guard queue.indices.contains(i) else { return }
    index = i
    let track = queue[i].track
    load(
      aac: track.localFile == nil
        && ["ogg", "opus", "wma", "ape"].contains(track.container?.lowercased() ?? "")
        && track.quality_ladder?.contains("AAC") == true)
  }
  private func load(aac: Bool) {
    observers.removeAll()
    player.pause()
    player.replaceCurrentItem(with: nil)
    usingAAC = aac
    active = false
    loading = false
    error = nil
    guard let track = current, let direct = track.localFile ?? session?.stream(track, hls: false)
    else {
      error = "Invalid audio link."
      return
    }
    let url =
      aac ? direct.appending(queryItems: [URLQueryItem(name: "quality", value: "aac")]) : direct
    let item = AVPlayerItem(url: url)
    loading = true
    item.publisher(for: \.status).receive(on: DispatchQueue.main).sink {
      [weak self, weak item] status in
      guard let self, let item, self.player.currentItem === item else { return }
      if status == .failed { self.failed() }
      if status == .readyToPlay {
        self.loading = false
        self.publish()
      }
    }.store(in: &observers)
    for name in [
      AVPlayerItem.didPlayToEndTimeNotification, AVPlayerItem.failedToPlayToEndTimeNotification,
    ] {
      NotificationCenter.default.publisher(for: name, object: item).receive(on: DispatchQueue.main)
        .sink { [weak self, weak item] _ in
          guard let self, let item, self.player.currentItem === item else { return }
          if name == AVPlayerItem.didPlayToEndTimeNotification {
            self.next(ended: true)
          } else {
            self.failed()
          }
        }.store(in: &observers)
    }
    player.replaceCurrentItem(with: item)
    resume()
  }
  private func failed() {
    if current?.localFile == nil && !usingAAC && current?.quality_ladder?.contains("AAC") == true {
      load(aac: true)
      return
    }
    pause()
    loading = false
    error = "Audio unavailable. Refresh the library and retry."
  }
  func pause() {
    player.pause()
    active = false
    publish()
  }
  func resume() {
    guard current != nil else { return }
    if error != nil {
      select(index)
      return
    }
    #if os(iOS)
      do {
        let audio = AVAudioSession.sharedInstance()
        try audio.setCategory(.playback, mode: .default)
        try audio.setActive(true)
        installCommands()
      } catch {
        self.error = "Audio session unavailable."
        loading = false
        return
      }
    #endif
    active = true
    player.play()
    publish()
  }
  func togglePlayback() { if active { pause() } else { resume() } }
  func seek(_ t: Double) {
    guard canSeek else { return }
    player.seek(to: CMTime(seconds: min(duration, max(0, t)), preferredTimescale: 600)) {
      [weak self] _ in Task { @MainActor in self?.publish() }
    }
  }
  func stop() {
    observers.removeAll()
    player.pause()
    player.replaceCurrentItem(with: nil)
    active = false
    loading = false
    error = nil
    expanded = false
    index = 0
    queue = []
    releaseControls()
  }
  func releaseControls() {
    #if os(iOS)
      guard !commands.isEmpty else { return }
      for (command, target) in commands { command.removeTarget(target) }
      commands.removeAll()
      interrupted = false
      MPRemoteCommandCenter.shared().changePlaybackPositionCommand.isEnabled = true
      events.removeAll()
      MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
      try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    #endif
  }
  private func publish() {
    #if os(iOS)
      guard let track = current, !commands.isEmpty else { return }
      MPRemoteCommandCenter.shared().changePlaybackPositionCommand.isEnabled = canSeek
      MPNowPlayingInfoCenter.default().nowPlayingInfo = [
        MPMediaItemPropertyTitle: track.title, MPMediaItemPropertyAlbumTitle: track.folder ?? "",
        MPMediaItemPropertyPlaybackDuration: duration,
        MPNowPlayingInfoPropertyElapsedPlaybackTime: time,
        MPNowPlayingInfoPropertyPlaybackRate: active ? 1.0 : 0.0,
      ]
    #endif
  }
  #if os(iOS)
    private var commands: [(MPRemoteCommand, Any)] = []
    private var events = Set<AnyCancellable>()
    private var interrupted = false
    private func installCommands() {
      guard commands.isEmpty else { return }
      let c = MPRemoteCommandCenter.shared()
      func bind(_ command: MPRemoteCommand, _ run: @escaping @MainActor (MusicDeck) -> Void) {
        let target = command.addTarget { [weak self] _ in
          Task { @MainActor in if let self { run(self) } }
          return .success
        }
        commands.append((command, target))
      }
      let scrub = c.changePlaybackPositionCommand.addTarget { [weak self] event in
        guard let change = event as? MPChangePlaybackPositionCommandEvent else {
          return .commandFailed
        }
        let seconds = change.positionTime
        Task { @MainActor in self?.seek(seconds) }
        return .success
      }
      commands.append((c.changePlaybackPositionCommand, scrub))
      bind(c.playCommand) { $0.resume() }
      bind(c.pauseCommand) { $0.pause() }
      bind(c.togglePlayPauseCommand) { $0.togglePlayback() }
      bind(c.nextTrackCommand) { $0.next() }
      bind(c.previousTrackCommand) { $0.previous() }
      NotificationCenter.default.publisher(for: AVAudioSession.interruptionNotification).receive(
        on: DispatchQueue.main
      ).sink { [weak self] note in
        guard let self, let value = note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt
        else { return }
        if value == AVAudioSession.InterruptionType.began.rawValue {
          self.interrupted = self.active
          self.pause()
        } else {
          let flags = note.userInfo?[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0
          if self.interrupted
            && AVAudioSession.InterruptionOptions(rawValue: flags).contains(.shouldResume)
          {
            self.resume()
          }
          self.interrupted = false
        }
      }.store(in: &events)
      NotificationCenter.default.publisher(for: AVAudioSession.routeChangeNotification).receive(
        on: DispatchQueue.main
      ).sink { [weak self] note in
        if let reason = note.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt,
          reason == AVAudioSession.RouteChangeReason.oldDeviceUnavailable.rawValue
        {
          self?.pause()
        }
      }.store(in: &events)
    }
  #endif
}
