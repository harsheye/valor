import AVKit
import SwiftUI

extension View {
  func player(item: Binding<Media?>, session: ShareSession, history: History) -> some View {
    #if os(iOS)
      fullScreenCover(item: item) { media in
        Playback(session: session, item: media, history: history)
      }
    #else
      sheet(item: item) { media in Playback(session: session, item: media, history: history) }
    #endif
  }
}

struct Playback: View {
  @EnvironmentObject var storage: OfflineStore
  @EnvironmentObject var music: MusicDeck
  let session: ShareSession
  let item: Media
  let history: History
  @State private var player = AVPlayer()
  @State private var failure = false
  @State private var loading = true
  @State private var attempt = 0
  @State private var offset = 0.0
  @State private var finished = false
  @Environment(\.dismiss) var dismiss
  @Environment(\.scenePhase) var phase

  var body: some View {
    ZStack {
      Color.black.ignoresSafeArea()
      VideoPlayer(player: player)
      if loading { ProgressView().tint(.white).allowsHitTesting(false) }
      if failure {
        VStack(spacing: 18) {
          Text("Can’t play this title").font(.title2.bold())
          Text("Refresh your library and check that HLS transcoding is enabled on the server.")
            .multilineTextAlignment(.center)
          Button("Retry") { attempt += 1 }.buttonStyle(.borderedProminent)
        }.padding().background(.black, in: RoundedRectangle(cornerRadius: 22))
      }
    }.overlay(alignment: .topLeading) {
      IconButton(icon: "close", label: "Close player") { dismiss() }.padding()
    }
    .preferredColorScheme(.dark)
    .task(id: attempt) {
      music.pause()
      music.releaseControls()
      await play()
    }
    .onChange(of: phase) { _, value in if value != .active { checkpoint() } }
    .onReceive(NotificationCenter.default.publisher(for: AVPlayerItem.didPlayToEndTimeNotification))
    { note in
      if let ended = note.object as? AVPlayerItem, ended === player.currentItem {
        finished = true
        history.save(item, 0, completed: true)
        dismiss()
      }
    }
    .onDisappear {
      player.pause()
      checkpoint()
      player.replaceCurrentItem(with: nil)
    }
  }

  private func checkpoint() {
    let pos = player.currentTime().seconds
    if !finished && pos.isFinite && pos > 0 { history.save(item, pos + offset) }
  }

  @MainActor private func play() async {
    failure = false
    loading = true
    var source = item
    source.localFile = item.localFile ?? storage.localCopy(item)
    let modes =
      source.localFile != nil || item.hls_stream_path == nil
      ? [false] : [item.preferHLS, !item.preferHLS]
    for hls in modes {
      guard !Task.isCancelled else { return }
      let seconds = history.position(item)
      guard let url = try? await session.playbackURL(source, hls: hls, start: seconds),
        !Task.isCancelled
      else { continue }
      offset = hls ? seconds : 0
      let current = AVPlayerItem(url: url)
      player.replaceCurrentItem(with: current)
      let start = Date()
      while current.status == .unknown && Date().timeIntervalSince(start) < 40 {
        do { try await Task.sleep(for: .milliseconds(150)) } catch { return }
      }
      guard !Task.isCancelled else { return }
      guard current.status == .readyToPlay else { continue }
      if !hls && seconds > 0 {
        await player.seek(to: CMTime(seconds: seconds, preferredTimescale: 600))
      }
      guard !Task.isCancelled else { return }
      loading = false
      player.play()
      var ticks = 0
      while current.status != .failed {
        do { try await Task.sleep(for: .seconds(1)) } catch { return }
        guard !Task.isCancelled else { return }
        ticks += 1
        if ticks % 10 == 0 && player.rate > 0 { checkpoint() }
        if player.timeControlStatus == .waitingToPlayAtSpecifiedRate
          && player.currentTime().seconds <= seconds - offset
          && Date().timeIntervalSince(start) > 50
        {
          break
        }
      }
      checkpoint()
      loading = true
    }
    player.pause()
    loading = false
    failure = true
  }
}
