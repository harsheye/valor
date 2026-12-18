import SwiftUI

struct Browser: View {
  let session: ShareSession
  let catalog: Catalog
  let shelves: [Shelf]
  let busy: Bool
  let message: String?
  let refresh: () async -> Void
  let disconnect: () -> Void
  let offline: () -> Void
  @State private var tab = "Home"
  @State private var filter = "All"
  @State private var query = ""
  @State private var selection: Shelf?
  @State private var playing: Media?
  @State private var confirm = false
  @EnvironmentObject var deck: MusicDeck
  @EnvironmentObject var history: History
  @EnvironmentObject var store: OfflineStore
  @Environment(\.accessibilityReduceMotion) var reduce
  @Namespace private var bar

  var body: some View {
    VStack(spacing: 0) {
      HStack {
        VStack(alignment: .leading) {
          Text("VALOR").tracking(3).bold().foregroundStyle(Theme.ember)
          Text(catalog.server_name).font(.caption).foregroundStyle(.secondary).lineLimit(1)
        }
        Spacer()
        if busy { ProgressView() }
        IconButton(icon: "folder_open", label: "Downloads and imports", action: offline).overlay(
          alignment: .topTrailing
        ) {
          if !store.progress.isEmpty || store.message != nil {
            Circle().fill(Theme.ember).frame(width: 9, height: 9)
          }
        }
        IconButton(icon: "refresh", label: "Refresh library") { Task { await refresh() } }.disabled(
          busy)
        IconButton(icon: "logout", label: "Disconnect") { confirm = true }.disabled(busy)
      }.padding(.horizontal, 18).padding(.vertical, 6)
      if let message { Text(message).font(.caption).foregroundStyle(Theme.ember) }
      ScrollView {
        if tab == "Music" {
          MusicLibrary(session: session, deck: deck)
        } else if shelves.isEmpty {
          Text("No media shared with this account.").padding()
        } else if tab == "Home" {
          home
        } else {
          library
        }
      }.id(tab).transition(.opacity).refreshable { await refresh() }
    }.safeAreaInset(edge: .bottom) {
      VStack(spacing: 6) {
        MiniPlayer(session: session, deck: deck)
        HStack(spacing: 2) {
          ForEach(["Home", "Library", "Music", "Search"], id: \.self) { name in
            Button {
              withAnimation(reduce ? nil : .spring(duration: 0.32, bounce: 0.13)) { tab = name }
            } label: {
              VStack(spacing: 2) {
                Glyph(
                  name == "Home"
                    ? "home"
                    : name == "Library"
                      ? "video_library" : name == "Music" ? "music_note" : "search")
                Text(name).font(.caption.bold())
              }
              .frame(maxWidth: .infinity, minHeight: 54)
              .foregroundStyle(tab == name ? Theme.ember : .white)
              .background {
                if tab == name {
                  Capsule().fill(Theme.ember.opacity(0.14)).matchedGeometryEffect(
                    id: "tab", in: bar)
                }
              }
            }.accessibilityAddTraits(tab == name ? .isSelected : []).buttonStyle(Press())
          }
        }.padding(5).background(.ultraThinMaterial, in: Capsule()).padding(.horizontal, 22).padding(
          .bottom, 4)
      }
    }.animation(reduce ? nil : .spring(duration: 0.32, bounce: 0.1), value: deck.current != nil)
      .sheet(isPresented: $deck.expanded) { NowPlaying(session: session, deck: deck) }
      .confirmationDialog(
        "Disconnect from \(catalog.server_name)?", isPresented: $confirm, titleVisibility: .visible
      ) { Button("Disconnect", role: .destructive, action: disconnect) }
      .sheet(item: $selection) { shelf in
        Details(session: session, shelf: shelf, history: history).preferredColorScheme(.dark)
      }
      .player(item: $playing, session: session, history: history)
  }

  private var home: some View {
    let resume = catalog.items.filter { $0.kind != "music" && history.position($0) > 0 }.sorted {
      history.date($0) > history.date($1)
    }
    let videos = shelves.filter { $0.first.kind != "music" }
    let hero = resume.first ?? videos.first?.first ?? shelves[0].first
    return LazyVStack(alignment: .leading, spacing: 24) {
      ZStack(alignment: .bottomLeading) {
        Art(session: session, item: hero).frame(height: 330)
        LinearGradient(colors: [.clear, .black.opacity(0.94)], startPoint: .top, endPoint: .bottom)
        VStack(alignment: .leading, spacing: 10) {
          Text(history.position(hero) > 0 ? "CONTINUE WATCHING" : "IN YOUR LIBRARY").tracking(2)
            .font(.caption.bold())
          Text(hero.series ?? hero.title).font(.largeTitle.bold()).lineLimit(3)
          if !hero.subtitle.isEmpty { Text(hero.subtitle).font(.subheadline) }
          if history.position(hero) > 0 && hero.duration_secs > 0 {
            ProgressView(value: min(1, history.position(hero) / hero.duration_secs))
          }
          HStack {
            ActionPill(label: history.position(hero) > 0 ? "Resume" : "Play") {
              if hero.kind == "music" { deck.play([hero]) } else { playing = hero }
            }
            IconButton(icon: "info", label: "Details") {
              if hero.kind == "music" {
                tab = "Music"
              } else {
                selection = shelves.first { $0.id == hero.groupID }
              }
            }
          }
        }.padding(18).modifier(Entrance(index: 0))
      }.clipShape(RoundedRectangle(cornerRadius: 24)).padding(.horizontal, 16)
      if !resume.isEmpty {
        rail(
          "Continue watching", items: resume.map { Shelf(id: $0.id, entries: [$0]) }, resume: true)
      }
      ForEach(["Movies", "Series", "Videos", "Music"], id: \.self) { name in
        let group = shelves.filter { $0.category == name }
        if !group.isEmpty { rail(name, items: group, resume: false) }
      }
    }.padding(.vertical, 12)
  }

  private func rail(_ name: String, items: [Shelf], resume: Bool) -> some View {
    VStack(alignment: .leading, spacing: 12) {
      Text(name).font(.title2.bold()).padding(.horizontal, 18)
      ScrollView(.horizontal, showsIndicators: false) {
        LazyHStack(alignment: .top, spacing: 12) {
          ForEach(items.indices, id: \.self) { index in
            tile(items[index], resume: resume).frame(width: resume ? 208 : 134).modifier(
              Entrance(index: index)
            )
            .scrollTransition { [reduce] content, phase in
              content.opacity(reduce || phase.isIdentity ? 1 : 0.78).scaleEffect(
                reduce || phase.isIdentity ? 1 : 0.96)
            }
          }
        }.scrollTargetLayout()
      }.contentMargins(.horizontal, 18, for: .scrollContent).scrollTargetBehavior(.viewAligned)
    }
  }

  private func tile(_ s: Shelf, resume: Bool = false) -> some View {
    Button {
      if s.first.kind == "music" {
        deck.play([s.first])
        deck.expanded = true
      } else if resume {
        playing = s.first
      } else {
        selection = s
      }
    } label: {
      VStack(alignment: .leading, spacing: 6) {
        Art(session: session, item: s.first).aspectRatio(resume ? 1.78 : 0.73, contentMode: .fit)
          .overlay(alignment: .bottom) {
            if resume && s.first.duration_secs > 0 {
              ProgressView(value: min(1, history.position(s.first) / s.first.duration_secs))
            }
          }
          .clipShape(RoundedRectangle(cornerRadius: 14))
        Text(s.title).font(.subheadline.bold()).lineLimit(2).multilineTextAlignment(.leading)
        Text(s.first.series != nil && !resume ? "\(s.entries.count) episodes" : s.first.subtitle)
          .font(.caption).foregroundStyle(.secondary).lineLimit(1)
      }
    }.buttonStyle(Press())
  }

  private var library: some View {
    let search = tab == "Search"
    let visible = shelves.filter { s in
      search
        ? query.isEmpty || s.title.localizedCaseInsensitiveContains(query)
          || s.entries.contains {
            ($0.episode_title ?? $0.title).localizedCaseInsensitiveContains(query)
          } : filter == "All" || s.category == filter
    }
    return LazyVStack(alignment: .leading, spacing: 16) {
      Text(tab).font(.largeTitle.bold())
      if search {
        HStack {
          Glyph("search")
          TextField("Titles and episodes", text: $query).textFieldStyle(.plain)
          if !query.isEmpty { IconButton(icon: "close", label: "Clear search") { query = "" } }
        }.padding(.horizontal, 12).frame(minHeight: 52).background(
          Theme.surface, in: RoundedRectangle(cornerRadius: 16))
      } else {
        ScrollView(.horizontal, showsIndicators: false) {
          HStack {
            ForEach(["All", "Movies", "Series", "Videos", "Music"], id: \.self) { name in
              Button {
                withAnimation(reduce ? nil : .easeInOut(duration: 0.2)) { filter = name }
              } label: {
                Text(name).font(.subheadline.bold()).padding(.horizontal, 16).frame(minHeight: 44)
                  .foregroundStyle(filter == name ? .black : .white).background(
                    filter == name ? Theme.ember : Theme.surface, in: Capsule())
              }.buttonStyle(Press()).accessibilityAddTraits(filter == name ? .isSelected : [])
            }
          }
        }
      }
      if visible.isEmpty { Text("No matching titles").foregroundStyle(.secondary) }
      LazyVGrid(
        columns: [GridItem(.adaptive(minimum: 106), spacing: 12, alignment: .top)], spacing: 22
      ) { ForEach(visible) { s in tile(s) } }
    }.padding(18)
  }
}
