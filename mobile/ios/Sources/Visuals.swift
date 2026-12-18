import SwiftUI

struct Glyph: View {
  let name: String
  let size: CGFloat
  init(_ name: String, _ size: CGFloat = 24) {
    self.name = name
    self.size = size
  }
  var body: some View {
    Image("mi_" + name).renderingMode(.template).resizable().scaledToFit().frame(
      width: size, height: size
    ).accessibilityHidden(true)
  }
}

struct Press: ButtonStyle {
  @Environment(\.accessibilityReduceMotion) var reduce
  func makeBody(configuration: Configuration) -> some View {
    configuration.label.opacity(configuration.isPressed ? 0.76 : 1)
      .scaleEffect(configuration.isPressed && !reduce ? 0.96 : 1)
      .animation(
        reduce ? nil : .spring(duration: 0.24, bounce: 0.24), value: configuration.isPressed)
  }
}

struct Art: View {
  let session: ShareSession
  let item: Media
  @Environment(\.accessibilityReduceMotion) var reduce
  var body: some View {
    Rectangle().fill(Theme.surface).overlay {
      GeometryReader { geo in
        ZStack {
          LinearGradient(
            colors: [Theme.ember.opacity(0.28), Color(white: 0.1)], startPoint: .topLeading,
            endPoint: .bottomTrailing)
          Glyph(item.series != nil ? "tv" : item.kind == "music" ? "music_note" : "movie", 38)
            .foregroundStyle(.white.opacity(0.35))
          AsyncImage(
            url: session.resource(item.thumb_path, route: "thumb"),
            transaction: Transaction(animation: reduce ? nil : .easeOut(duration: 0.24))
          ) { phase in
            if let image = phase.image {
              image.resizable().scaledToFill().frame(width: geo.size.width, height: geo.size.height)
                .transition(.opacity)
            }
          }
        }.frame(width: geo.size.width, height: geo.size.height).clipped()
      }
    }.accessibilityHidden(true)
  }
}

struct ActionPill: View {
  let label: String
  let action: () -> Void
  var body: some View {
    Button(action: action) {
      HStack(spacing: 4) {
        Glyph("play_arrow")
        Text(label).bold()
      }.padding(.horizontal, 22).frame(minHeight: 48).foregroundStyle(.black).background(
        Theme.ember, in: Capsule())
    }.buttonStyle(Press())
  }
}

struct IconButton: View {
  let icon: String
  let label: String
  let action: () -> Void
  var body: some View {
    Button(action: action) {
      Glyph(icon).frame(width: 44, height: 44).background(.ultraThinMaterial, in: Circle())
    }.accessibilityLabel(label).buttonStyle(Press())
  }
}

// Small, bounded delays keep controls responsive when scrolling or changing tabs.
struct Entrance: ViewModifier {
  let index: Int
  @State private var shown = false
  @Environment(\.accessibilityReduceMotion) private var reduce
  func body(content: Content) -> some View {
    content.opacity(shown || reduce ? 1 : 0)
      .offset(y: shown || reduce ? 0 : 10)
      .onAppear {
        withAnimation(reduce ? nil : .easeOut(duration: 0.24).delay(Double(min(index, 4)) * 0.035))
        { shown = true }
      }
  }
}
