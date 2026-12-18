import SwiftUI

struct Details: View {
  let session: ShareSession
  let shelf: Shelf
  @ObservedObject var history: History
  @State private var season: Int?
  @State private var playing: Media?
  @State private var detail: MediaDetail?
  @State private var failed = false
  @Environment(\.dismiss) private var dismiss
  @Environment(\.accessibilityReduceMotion) private var reduce

  var body: some View {
    let seasons = Set(shelf.entries.map { $0.season_number ?? 1 }).sorted()
    let recent = shelf.entries.filter { history.position($0) > 0 }.max {
      history.date($0) < history.date($1)
    }
    let current = season ?? recent?.season_number ?? seasons.first(where: { $0 > 0 }) ?? seasons[0]
    let episodes = shelf.entries.filter { ($0.season_number ?? 1) == current }
    let item =
      episodes.filter { history.position($0) > 0 }.max { history.date($0) < history.date($1) }
      ?? episodes[0]
    return ScrollView {
      VStack(alignment: .leading, spacing: 16) {
        Art(session: session, item: item).frame(height: 235).overlay(
          LinearGradient(colors: [.clear, .black], startPoint: .center, endPoint: .bottom))
        VStack(alignment: .leading, spacing: 16) {
          Text(shelf.title).font(.largeTitle.bold()).modifier(Entrance(index: 0))
          HStack {
            Text(item.subtitle).foregroundStyle(.secondary)
            if let rating = item.tmdb_rating {
              Glyph("stars", 18).foregroundStyle(Theme.ember)
              Text(rating, format: .number.precision(.fractionLength(1)))
            }
          }.font(.subheadline).modifier(Entrance(index: 1))
          if let genres = item.genres, !genres.isEmpty {
            Text(genres.joined(separator: " · ")).font(.callout)
          }
          HStack {
            ActionPill(label: history.position(item) > 0 ? "Resume" : "Play") { playing = item }
            if item.series == nil { SaveButton(session: session, item: item) }
            if history.position(item) > 0 {
              IconButton(icon: "replay", label: "Start over") {
                history.save(item, 0)
                playing = item
              }
            }
          }.modifier(Entrance(index: 2))
          if item.series != nil {
            Text("Episodes").font(.title2.bold())
            ScrollView(.horizontal, showsIndicators: false) {
              HStack {
                ForEach(seasons, id: \.self) { n in
                  Button {
                    withAnimation(reduce ? nil : .easeInOut(duration: 0.22)) { season = n }
                  } label: {
                    Text(n == 0 ? "Specials" : "Season \(n)").bold().padding(.horizontal, 14).frame(
                      minHeight: 44
                    ).background(
                      n == current ? Theme.ember.opacity(0.24) : Theme.surface, in: Capsule())
                  }.buttonStyle(Press()).accessibilityAddTraits(n == current ? .isSelected : [])
                }
              }
            }
            LazyVStack(spacing: 14) {
              ForEach(episodes) { ep in
                HStack {
                  Button {
                    playing = ep
                  } label: {
                    HStack {
                      Art(session: session, item: ep).frame(width: 104, height: 64).clipShape(
                        RoundedRectangle(cornerRadius: 10))
                      VStack(alignment: .leading, spacing: 4) {
                        Text(ep.episodeLabel).font(.caption).foregroundStyle(.secondary)
                        Text(ep.episode_title ?? ep.title).font(.subheadline.bold()).lineLimit(2)
                          .multilineTextAlignment(.leading)
                        if history.position(ep) > 0 && ep.duration_secs > 0 {
                          ProgressView(value: min(1, history.position(ep) / ep.duration_secs))
                        }
                      }
                      Spacer()
                      Glyph("play_arrow")
                    }
                  }.buttonStyle(Press())
                  SaveButton(session: session, item: ep)
                }
              }
            }.id(current).transition(reduce ? .identity : .opacity.combined(with: .offset(y: 8)))
          }
          Divider()
          Text(item.series == nil ? "Media details" : "Media details · \(item.episodeLabel)").font(
            .headline)
          Text(
            [
              item.container, detail?.video_codec ?? item.video_codec,
              detail?.audio_codec ?? item.audio_codec,
            ].compactMap { $0?.uppercased() }.joined(separator: " · ")
          ).foregroundStyle(.secondary)
          if let detail {
            Text(ByteCountFormatter.string(fromByteCount: detail.size_bytes, countStyle: .file))
            tracks("Audio", detail.audio_tracks)
            tracks("Subtitles", detail.subtitle_tracks)
          } else if failed {
            Text("Additional details unavailable.").foregroundStyle(.secondary)
          } else {
            ProgressView()
          }
        }.padding(.horizontal, 20)
      }.padding(.bottom, 32)
    }.background(.black).overlay(alignment: .topTrailing) {
      IconButton(icon: "close", label: "Close details") { dismiss() }.padding()
    }
    .task(id: item.id) {
      detail = nil
      failed = false
      do {
        let info = try await session.detail(item)
        try Task.checkCancellation()
        detail = info
      } catch { if !Task.isCancelled { failed = true } }
    }
    .player(item: $playing, session: session, history: history)
  }
  @ViewBuilder func tracks(_ title: String, _ list: [MediaDetail.Track]) -> some View {
    if !list.isEmpty {
      Text(title).bold()
      Text(list.map { $0.language ?? $0.title ?? $0.codec ?? "Unknown" }.joined(separator: ", "))
        .foregroundStyle(.secondary)
    }
  }
}
