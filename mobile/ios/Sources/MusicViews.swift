import SwiftUI

private func clockText(_ time: Double) -> String {
  let seconds = Int(max(0, time))
  return String(format: "%d:%02d", seconds / 60, seconds % 60)
}

struct MusicLibrary: View {
  let session: ShareSession
  @ObservedObject var deck: MusicDeck
  @State private var section = "Tracks"
  @State private var selected: UUID?
  @State private var folder: String?
  @State private var creating = false
  @State private var adding: Media?
  @State private var name = ""
  @State private var query = ""
  @Environment(\.accessibilityReduceMotion) var reduce
  private var list: Playlist? { deck.lists.first { $0.id == selected } }
  private var visible: [Media] {
    let items = list.map(deck.tracks) ?? deck.songs
    return items.filter { item in
      (folder == nil || (item.folder ?? "") == folder)
        && (query.isEmpty || item.title.localizedCaseInsensitiveContains(query)
          || (item.folder ?? "").localizedCaseInsensitiveContains(query))
    }
  }
  var body: some View {
    LazyVStack(alignment: .leading, spacing: 16) {
      HStack {
        if selected != nil || folder != nil {
          IconButton(icon: "arrow_back", label: "Back") {
            selected = nil
            folder = nil
            query = ""
          }
        }
        Text(list?.name ?? folder.map { $0.isEmpty ? "Unfiled" : $0 } ?? "Music").font(
          .largeTitle.bold()
        ).lineLimit(2)
        Spacer()
        IconButton(icon: "add", label: "Create playlist") {
          adding = nil
          creating = true
        }
      }
      if selected == nil && folder == nil {
        ScrollView(.horizontal, showsIndicators: false) {
          HStack {
            ForEach(["Tracks", "Folders", "Playlists", "Favourites"], id: \.self) { key in
              Button {
                withAnimation(reduce ? nil : .easeInOut(duration: 0.2)) {
                  section = key
                  query = ""
                  if key == "Favourites" {
                    selected = deck.favourite?.id
                    section = "Tracks"
                  }
                }
              } label: {
                Text(key).font(.subheadline.bold()).padding(.horizontal, 14).frame(minHeight: 44)
                  .foregroundStyle(section == key ? .black : .white).background(
                    section == key ? Theme.ember : Theme.surface, in: Capsule())
              }.buttonStyle(Press()).accessibilityAddTraits(section == key ? .isSelected : [])
            }
          }
        }
      }
      if section == "Playlists" && selected == nil {
        ForEach(deck.lists) { entry in
          HStack {
            Button {
              selected = entry.id
            } label: {
              row("queue_music", entry.name, "\(deck.tracks(entry).count) tracks")
            }.buttonStyle(Press())
            if entry.id != deck.favourite?.id {
              IconButton(icon: "delete", label: "Delete playlist") { deleting = entry }
            }
          }
        }
      } else if section == "Folders" && folder == nil {
        let folders = Dictionary(grouping: deck.songs) { $0.folder ?? "" }
        ForEach(folders.keys.sorted(), id: \.self) { key in
          Button {
            folder = key
          } label: {
            row("album", key.isEmpty ? "Unfiled" : key, "\(folders[key]?.count ?? 0) tracks")
          }.buttonStyle(Press())
        }
      } else {
        let tracks = visible
        HStack {
          Glyph("search")
          TextField("Search music", text: $query).textFieldStyle(.plain)
          if !query.isEmpty { IconButton(icon: "close", label: "Clear search") { query = "" } }
        }.padding(.horizontal, 12).frame(minHeight: 48).background(
          Theme.surface, in: RoundedRectangle(cornerRadius: 16))
        if !tracks.isEmpty {
          HStack {
            ActionPill(label: "Play all") { deck.play(tracks) }
            IconButton(icon: "shuffle", label: "Shuffle all") { deck.play(tracks.shuffled()) }
            Spacer()
            Text("\(tracks.count) tracks").font(.caption).foregroundStyle(.secondary)
          }
        } else {
          Text(
            deck.songs.isEmpty
              ? "Share an audio folder from Valor Desktop to see tracks here."
              : query.isEmpty ? "Use the menu beside a track to add it here." : "No matching tracks"
          ).foregroundStyle(.secondary)
        }
        ForEach(tracks) { track in
          HStack {
            Button {
              deck.play(tracks, at: tracks.firstIndex(of: track) ?? 0)
            } label: {
              HStack(spacing: 12) {
                Art(session: session, item: track).frame(width: 54, height: 54).clipShape(
                  RoundedRectangle(cornerRadius: 10))
                VStack(alignment: .leading, spacing: 4) {
                  Text(track.title).font(.headline).lineLimit(1).foregroundStyle(
                    deck.current?.id == track.id ? Theme.ember : .white)
                  Text(
                    [
                      track.folder, track.container?.uppercased(),
                      track.duration_secs > 0 ? clockText(track.duration_secs) : nil,
                    ].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")
                  ).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
                Spacer()
              }.contentShape(Rectangle())
            }.buttonStyle(Press())
            SaveButton(session: session, item: track)
            Menu {
              Button("Play next") { deck.enqueue(track, next: true) }
              Button("Add to queue") { deck.enqueue(track, next: false) }
              ForEach(deck.lists) { entry in
                Button((entry.ids.contains(track.id) ? "Remove from " : "Add to ") + entry.name) {
                  deck.toggle(track, in: entry)
                }
              }
              Button("New playlist…") {
                adding = track
                creating = true
              }
            } label: {
              Glyph("more_horiz").frame(width: 44, height: 44)
            }.accessibilityLabel("Options for \(track.title)")
          }
        }
      }
    }.padding(18).modifier(Entrance(index: 0))
      .alert("New playlist", isPresented: $creating) {
        TextField("Playlist name", text: $name)
        Button("Cancel", role: .cancel) { name = "" }
        Button("Create") {
          deck.create(name, adding: adding)
          name = ""
          if adding == nil {
            section = "Playlists"
            selected = nil
            folder = nil
          }
        }.disabled(name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
      }
      .confirmationDialog(
        "Delete playlist?",
        isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }),
        presenting: deleting
      ) { entry in
        Button("Delete \(entry.name)", role: .destructive) { deck.delete(entry) }
      }
  }
  @State private var deleting: Playlist?
  private func row(_ icon: String, _ title: String, _ detail: String) -> some View {
    HStack {
      Glyph(icon).foregroundStyle(Theme.ember).frame(width: 52, height: 52).background(
        Theme.surface, in: RoundedRectangle(cornerRadius: 12))
      VStack(alignment: .leading) {
        Text(title).font(.headline)
        Text(detail).font(.caption).foregroundStyle(.secondary)
      }
      Spacer()
    }.contentShape(Rectangle())
  }
}

struct MiniPlayer: View {
  var openPlayer: (() -> Void)? = nil
  let session: ShareSession
  @ObservedObject var deck: MusicDeck
  @Environment(\.accessibilityReduceMotion) var reduce
  var body: some View {
    if let track = deck.current {
      HStack(spacing: 6) {
        Button {
          if let openPlayer { openPlayer() } else { deck.expanded = true }
        } label: {
          HStack {
            Art(session: session, item: track).frame(width: 46, height: 46).clipShape(
              RoundedRectangle(cornerRadius: 10))
            VStack(alignment: .leading, spacing: 3) {
              Text(track.title).font(.subheadline.bold()).lineLimit(1)
              Text(
                deck.error != nil
                  ? "Open to retry"
                  : deck.loading ? "Loading…" : deck.active ? "Now playing" : "Paused"
              ).font(.caption).foregroundStyle(Theme.ember)
            }
            Spacer()
          }.contentShape(Rectangle())
        }.buttonStyle(Press()).accessibilityHint("Open Now Playing")
        IconButton(
          icon: deck.active ? "pause" : "play_arrow", label: deck.active ? "Pause" : "Play"
        ) { deck.togglePlayback() }
        IconButton(icon: "skip_next", label: "Next track") { deck.next() }
      }.padding(8).background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 20)).padding(
        .horizontal, 18
      )
      .transition(reduce ? .identity : .move(edge: .bottom).combined(with: .opacity))
    }
  }
}

struct NowPlaying: View {
  let session: ShareSession
  @ObservedObject var deck: MusicDeck
  @State private var queueOpen = false
  @State private var playlistTitle = ""
  @State private var pendingTrack: Media?
  @State private var scrub: Double?
  @Environment(\.accessibilityReduceMotion) var reduce
  @Environment(\.dismiss) var dismiss
  var body: some View {
    if let track = deck.current {
      ScrollView {
        VStack(spacing: 22) {
          HStack {
            IconButton(icon: "expand_more", label: "Minimize") { dismiss() }
            Spacer()
            Text("NOW PLAYING").tracking(2).font(.caption.bold())
            Spacer()
            IconButton(icon: "queue_music", label: "Show queue") { queueOpen = true }
          }
          Art(session: session, item: track).aspectRatio(1, contentMode: .fit).clipShape(
            RoundedRectangle(cornerRadius: 28)
          ).shadow(color: .black.opacity(0.4), radius: 20, y: 12)
            .scaleEffect(deck.active || reduce ? 1 : 0.91).animation(
              reduce ? nil : .spring(duration: 0.38, bounce: 0.15), value: deck.active
            )
            .id(track.id).modifier(Entrance(index: 0))
          HStack {
            VStack(alignment: .leading, spacing: 5) {
              Text(track.title).font(.title2.bold()).lineLimit(3)
              Text(track.folder ?? session.base.host ?? "Valor Share").font(.subheadline)
                .foregroundStyle(.secondary)
            }
            Spacer()
            Menu {
              ForEach(deck.lists.dropFirst()) { entry in
                Button((entry.ids.contains(track.id) ? "Remove from " : "Add to ") + entry.name) {
                  deck.toggle(track, in: entry)
                }
              }
              Button("New playlist…") { pendingTrack = track }
            } label: {
              Glyph("playlist_add").frame(width: 44, height: 44).background(
                .ultraThinMaterial, in: Circle())
            }.accessibilityLabel("Manage playlists")
            if let fav = deck.favourite {
              let saved = fav.ids.contains(track.id)
              IconButton(
                icon: saved ? "favorite" : "favorite_border",
                label: saved ? "Remove from favourites" : "Favourite"
              ) { deck.toggle(track, in: fav) }.foregroundStyle(saved ? Theme.ember : .white)
            }
          }.modifier(Entrance(index: 1))
          if let error = deck.error { Text(error).foregroundStyle(Theme.ember) }
          TimelineView(.periodic(from: .now, by: 1)) { _ in
            let end = max(1, deck.duration)
            let value = min(end, scrub ?? deck.time)
            VStack {
              Slider(
                value: Binding(get: { value }, set: { scrub = $0 }), in: 0...end,
                onEditingChanged: { editing in
                  if !editing, let target = scrub {
                    deck.seek(target)
                    scrub = nil
                  }
                }
              ).disabled(!deck.canSeek).accessibilityLabel("Playback position")
              HStack {
                Text(clockText(value))
                Spacer()
                Text(deck.duration > 0 ? clockText(deck.duration) : "–:––")
              }.font(.caption.monospacedDigit()).foregroundStyle(.secondary)
            }
          }
          HStack(spacing: 4) {
            IconButton(icon: "shuffle", label: "Shuffle upcoming tracks") { deck.shuffle() }
              .disabled(deck.index + 2 >= deck.queue.count)
            Spacer(minLength: 0)
            IconButton(icon: "skip_previous", label: "Previous track") { deck.previous() }
            Button {
              deck.togglePlayback()
            } label: {
              Glyph(deck.active ? "pause" : "play_arrow", 40).frame(width: 64, height: 64)
                .foregroundStyle(.black).background(Theme.ember, in: Circle())
            }.accessibilityLabel(deck.active ? "Pause" : "Play").buttonStyle(Press())
            IconButton(icon: "skip_next", label: "Next track") { deck.next() }
            Spacer(minLength: 0)
            IconButton(
              icon: deck.repeatMode == 2 ? "repeat_one" : "repeat",
              label: ["Repeat off", "Repeat all", "Repeat one"][deck.repeatMode]
            ) { deck.repeatMode = (deck.repeatMode + 1) % 3 }.foregroundStyle(
              deck.repeatMode == 0 ? .white : Theme.ember)
          }.modifier(Entrance(index: 2))
          Text("\(deck.index+1) of \(deck.queue.count)").font(.caption).foregroundStyle(.secondary)
        }.frame(maxWidth: 480).padding(20).frame(maxWidth: .infinity)
      }.background(
        LinearGradient(
          colors: [Theme.ember.opacity(0.22), .black], startPoint: .topLeading, endPoint: .bottom
        ).ignoresSafeArea()
      ).preferredColorScheme(.dark)
        .onChange(of: track.id) { _, _ in scrub = nil }
        .alert(
          "New playlist",
          isPresented: Binding(
            get: { pendingTrack != nil }, set: { if !$0 { pendingTrack = nil } }),
          presenting: pendingTrack
        ) { song in
          TextField("Playlist name", text: $playlistTitle)
          Button("Cancel", role: .cancel) { playlistTitle = "" }
          Button("Create") {
            deck.create(playlistTitle, adding: song)
            playlistTitle = ""
          }.disabled(playlistTitle.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
        }
        .sheet(isPresented: $queueOpen) { MusicQueue(deck: deck) }
    }
  }
}

struct MusicQueue: View {
  @ObservedObject var deck: MusicDeck
  @Environment(\.dismiss) var dismiss
  var body: some View {
    VStack {
      HStack {
        Text("Queue").font(.title.bold())
        Spacer()
        #if os(iOS)
          EditButton()
        #endif
        IconButton(icon: "close", label: "Close queue") { dismiss() }
      }.padding()
      List {
        ForEach(deck.queue) { entry in
          HStack {
            Button {
              if let i = deck.queue.firstIndex(where: { $0.id == entry.id }) { deck.select(i) }
            } label: {
              HStack {
                if deck.queue.indices.contains(deck.index) && deck.queue[deck.index].id == entry.id
                {
                  Glyph("music_note").foregroundStyle(Theme.ember)
                }
                Text(entry.track.title).lineLimit(2)
                Spacer()
              }.contentShape(Rectangle())
            }.buttonStyle(Press())
            IconButton(icon: "delete", label: "Remove from queue") {
              if let i = deck.queue.firstIndex(where: { $0.id == entry.id }) { deck.remove(i) }
            }
          }
        }.onMove { offsets, target in deck.move(offsets, to: target) }
      }
      Button("Clear queue", role: .destructive) {
        dismiss()
        deck.stop()
      }.padding()
    }.preferredColorScheme(.dark)
  }
}
