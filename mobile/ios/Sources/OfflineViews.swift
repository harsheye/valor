import SwiftUI
import UniformTypeIdentifiers

struct SaveButton: View {
  @EnvironmentObject var store: OfflineStore
  let session: ShareSession
  let item: Media
  var body: some View {
    if store.saved(item) {
      Glyph("check_circle").foregroundStyle(Theme.ember).frame(width: 44, height: 44)
        .accessibilityElement().accessibilityLabel("Saved offline")
    } else if let value = store.progress[item.id] {
      Button {
        store.cancel(item.id)
      } label: {
        ZStack {
          ProgressView(value: value).progressViewStyle(.circular)
          Glyph("close", 16)
        }.frame(width: 44, height: 44)
      }.accessibilityLabel("Cancel download").buttonStyle(Press())
    } else {
      IconButton(icon: "file_download", label: "Download \(item.title)") {
        store.start(item, session: session)
      }
    }
  }
}

struct OfflineLibrary: View {
  @EnvironmentObject var store: OfflineStore
  @EnvironmentObject var history: History
  @EnvironmentObject var deck: MusicDeck
  @Environment(\.dismiss) var dismiss
  @Environment(\.accessibilityReduceMotion) var reduce
  let session: ShareSession?
  let items: [Media]
  @State private var expanded = false
  @State private var picker = false
  @State private var deleting: StoredFile?
  @State private var playing: Media?
  private var source: ShareSession {
    session ?? ShareSession(base: store.root, token: "", key: Data())
  }
  private func bytes(_ count: Int64) -> String {
    ByteCountFormatter.string(fromByteCount: count, countStyle: .file)
  }
  var body: some View {
    VStack(spacing: 12) {
      HStack {
        Text("On device").font(.largeTitle.bold())
        Spacer()
        IconButton(icon: "file_upload", label: "Import from Files") { picker = true }.disabled(
          store.importing)
        IconButton(icon: "close", label: "Close storage") { dismiss() }
      }.padding(.horizontal, 16)
      ScrollView {
        LazyVStack(alignment: .leading, spacing: 16) {
          storage
          if store.importing { ProgressView("Importing…") }
          if let message = store.message {
            HStack {
              Text(message).font(.callout).foregroundStyle(Theme.ember)
              Spacer()
              IconButton(icon: "close", label: "Dismiss error") { store.message = nil }
            }
          }
          ForEach(store.progress.keys.sorted(), id: \.self) { id in
            HStack {
              VStack(alignment: .leading) {
                Text(items.first { $0.id == id }?.title ?? "Download").lineLimit(1)
                let value = store.progress[id] ?? 0
                ProgressView(value: value)
                Text(
                  value >= 1
                    ? "Verifying…" : value.formatted(.percent.precision(.fractionLength(0)))
                ).font(.caption)
              }
              IconButton(icon: "close", label: "Cancel download") { store.cancel(id) }
            }
          }
          if store.entries.isEmpty {
            VStack(alignment: .leading, spacing: 12) {
              Glyph("folder_open", 40).foregroundStyle(Theme.ember)
              Text("Take your library with you").font(.title2.bold())
              Text("Download an original from a title or import a video or song from Files.")
                .foregroundStyle(.secondary)
              Button("Import files") { picker = true }.buttonStyle(.borderedProminent).disabled(
                store.importing)
            }.padding(.vertical, 26).modifier(Entrance(index: 1))
          }
          ForEach([true, false], id: \.self) { download in
            let files = store.entries.filter { ($0.media.origin != nil) == download }
            if !files.isEmpty {
              Text(download ? "Downloads" : "Imported").font(.title2.bold())
              ForEach(files) { file in
                HStack {
                  Button {
                    let item = store.playable(file)
                    if item.kind == "music" {
                      let audio = store.entries.filter { $0.media.kind == "music" }
                      deck.play(
                        audio.map(store.playable), at: audio.firstIndex { $0.id == file.id } ?? 0)
                    } else {
                      playing = item
                    }
                  } label: {
                    HStack(spacing: 12) {
                      Glyph(file.media.kind == "music" ? "music_note" : "movie").frame(
                        width: 48, height: 52
                      ).background(Theme.surface, in: RoundedRectangle(cornerRadius: 12))
                      VStack(alignment: .leading, spacing: 4) {
                        Text(file.media.title).font(.headline).lineLimit(2)
                        Text(
                          [file.media.subtitle, bytes(file.bytes)].filter { !$0.isEmpty }.joined(
                            separator: " · ")
                        ).font(.caption).foregroundStyle(.secondary)
                        if history.position(file.media) > 0 && file.media.duration_secs > 0 {
                          ProgressView(
                            value: min(1, history.position(file.media) / file.media.duration_secs))
                        }
                      }
                      Spacer()
                      Glyph("play_arrow")
                    }.contentShape(Rectangle())
                  }.buttonStyle(Press())
                  IconButton(icon: "delete", label: "Remove \(file.media.title)") {
                    deleting = file
                  }
                }
              }
            }
          }
        }.padding(.horizontal, 18).padding(.bottom, 20)
      }
      MiniPlayer(openPlayer: { expanded = true }, session: source, deck: deck)
    }.padding(.vertical, 16).background(Color.black.ignoresSafeArea()).preferredColorScheme(.dark)
      .animation(reduce ? nil : .easeOut(duration: 0.22), value: store.entries.count)
      .onChange(of: deck.current == nil) { _, empty in if empty { expanded = false } }
      .sheet(isPresented: $expanded) { NowPlaying(session: source, deck: deck) }
      .player(item: $playing, session: source, history: history)
      .fileImporter(
        isPresented: $picker, allowedContentTypes: [.movie, .audio], allowsMultipleSelection: true
      ) { result in
        switch result {
        case .success(let urls): Task { await store.importFiles(urls) }
        case .failure(let error): store.message = error.localizedDescription
        }
      }
      .confirmationDialog(
        "Remove this device copy?",
        isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }),
        titleVisibility: .visible, presenting: deleting
      ) { file in
        Button("Remove \(file.media.title)", role: .destructive) {
          let url = store.playable(file).localFile
          if deck.queue.contains(where: { $0.track.localFile == url }) { deck.stop() }
          store.remove(file)
        }
      } message: { _ in
        Text("The original file stays in Files or on your server.")
      }
  }

  private var storage: some View {
    let total = store.entries.reduce(Int64(0)) { $0 + $1.bytes }
    let free =
      (try? URL.applicationSupportDirectory.resourceValues(forKeys: [.volumeAvailableCapacityKey])
        .volumeAvailableCapacity) ?? 0
    return VStack(alignment: .leading, spacing: 12) {
      HStack {
        Glyph("storage")
        Text(bytes(total) + " used").bold()
        Spacer()
        Text(bytes(Int64(free)) + " free").font(.caption)
      }
      HStack {
        VStack(alignment: .leading) {
          Text(history.pending == 0 ? "Watch progress" : "\(history.pending) pending updates").font(
            .subheadline.bold())
          Text(
            items.isEmpty
              ? "Connect to sync downloads." : history.status ?? "Syncs when connected."
          ).font(.caption).foregroundStyle(.secondary)
        }
        Spacer()
        if history.syncing {
          ProgressView()
        } else if let session, !items.isEmpty {
          IconButton(icon: "sync", label: "Sync watch progress") {
            Task { await history.sync(session, items, full: true) }
          }
        }
      }
    }.padding().background(Theme.surface, in: RoundedRectangle(cornerRadius: 20)).modifier(
      Entrance(index: 0))
  }
}
