import SwiftUI

@main
struct ValorApp: App {
  var body: some Scene { WindowGroup { ShareView().tint(Theme.ember).preferredColorScheme(.dark) } }
}

enum Theme {
  static let ember = Color(red: 1, green: 0.45, blue: 0.23)
  static let surface = Color.white.opacity(0.07)
}

struct ShareView: View {
  @StateObject private var history = History()
  @StateObject private var storage = OfflineStore()
  @Environment(\.scenePhase) private var phase
  @State private var offline = false
  @StateObject private var deck = MusicDeck()
  @State private var host = ""
  @State private var user = ""
  @State private var password = ""
  @State private var session: ShareSession?
  @State private var catalog: Catalog?
  @State private var message: String?
  @State private var busy = false
  @State private var restored = false
  @State private var shelves: [Shelf] = []

  var body: some View {
    NavigationStack {
      ZStack {
        Color.black.ignoresSafeArea()
        RadialGradient(
          colors: [Theme.ember.opacity(0.19), .clear], center: .topLeading, startRadius: 0,
          endRadius: 420
        ).ignoresSafeArea()
        if let catalog, let session {
          Browser(
            session: session, catalog: catalog, shelves: shelves, busy: busy, message: message,
            refresh: connect, disconnect: disconnect, offline: { offline = true })
        } else {
          pairing
        }
      }
      .safeAreaInset(edge: .bottom) {
        if catalog == nil {
          Button {
            offline = true
          } label: {
            HStack {
              Glyph("folder_open")
              Text("On device · Downloads and imports")
            }.frame(minHeight: 48)
          }.buttonStyle(Press())
        }
      }
      .toolbar {
        if session != nil && catalog == nil {
          ToolbarItem(placement: .primaryAction) {
            Button("Disconnect", action: disconnect).disabled(busy)
          }
        }
      }
    }
    .sheet(isPresented: $offline) { OfflineLibrary(session: session, items: catalog?.items ?? []) }
    .environmentObject(deck).environmentObject(history).environmentObject(storage)
    .task(id: phase) {
      while phase == .active && !Task.isCancelled {
        if let session, let catalog, history.pending > 0 {
          await history.sync(session, catalog.items)
        } else if session != nil && catalog == nil && history.pending > 0 && !busy {
          await connect()
        }
        do { try await Task.sleep(for: .seconds(20)) } catch { return }
      }
    }
    .task {
      guard !restored else { return }
      restored = true
      do {
        if let saved = try SessionStore.load() {
          session = saved
          host = "\(saved.base.host ?? ""):\(saved.base.port ?? 9472)"
          await connect()
        }
      } catch { message = error.localizedDescription }
    }
  }

  private var pairing: some View {
    ScrollView {
      VStack(alignment: .leading, spacing: 18) {
        HStack {
          Glyph("play_arrow")
          Text("VALOR")
        }.font(.headline).tracking(3).foregroundStyle(
          Theme.ember
        ).padding(.top, 44)
        Text("Connect to your library").font(.largeTitle.bold())
        Text("Enable Valor Share on your computer and join the same trusted Wi-Fi network.")
          .foregroundStyle(.secondary)
        VStack(alignment: .leading, spacing: 10) {
          Text("Server address").font(.headline)
          TextField("192.168.1.10:9472", text: $host).disabled(session != nil)
            #if os(iOS)
              .keyboardType(.URL).textInputAutocapitalization(.never)
            #endif
            .fieldStyle()
          Text("Use your computer’s local IP or .local name. The default port is 9472.").font(
            .footnote
          ).foregroundStyle(.secondary)
        }.padding(.vertical, 8)
        if session == nil {
          #if os(iOS)
            ScanButton(host: $host, message: $message)
          #endif
          Text("Share credentials").font(.headline)
          TextField("Username", text: $user)
            #if os(iOS)
              .textInputAutocapitalization(.never)
            #endif
            .fieldStyle()
          SecureField("Password", text: $password).fieldStyle()
          Text("Leave both fields empty for an open share.").font(.footnote).foregroundStyle(
            .secondary)
        }
        feedback
        Button {
          Task { await connect() }
        } label: {
          Text(session == nil ? "Connect" : "Retry connection").bold().frame(
            maxWidth: .infinity, minHeight: 40)
        }.buttonStyle(.borderedProminent).foregroundStyle(.black).disabled(host.isEmpty)
        Text(
          "Only the session is saved in Keychain. The local connection does not verify the server’s identity."
        ).font(.footnote).foregroundStyle(.secondary)
      }.padding(24).frame(maxWidth: 520).disabled(busy)
    }
  }
  @ViewBuilder private var feedback: some View {
    if busy { ProgressView("Connecting…") }
    if let message { Text(message).foregroundStyle(Theme.ember).font(.callout) }
  }

  private func disconnect() {
    do {
      try SessionStore.clear()
      message = nil
    } catch {
      message = "Could not remove saved session. \(error.localizedDescription)"
      return
    }
    deck.stop()
    for id in storage.progress.keys { storage.cancel(id) }
    session = nil
    catalog = nil
    password = ""
    shelves = []
  }

  private func connect() async {
    guard !busy else { return }
    busy = true
    message = nil
    defer {
      busy = false
      password = ""
    }
    do {
      let active: ShareSession
      if let session {
        active = session
      } else {
        active = try await ShareClient.connect(
          ShareClient.address(host), user: user, password: password)
      }
      let result = try await ShareClient.catalog(active)
      if session == nil { try SessionStore.save(active) }
      session = active
      shelves = await Task.detached { Shelf.group(result.items) }.value
      deck.configure(active, result.items)
      catalog = result
      Task { await history.sync(active, result.items, full: true) }
    } catch ShareError.denied {
      disconnect()
      if message == nil { message = ShareError.denied.localizedDescription }
    } catch { message = error.localizedDescription }
  }
}

extension View {
  func fieldStyle() -> some View {
    self.autocorrectionDisabled().textFieldStyle(.plain).padding().background(
      Theme.surface, in: RoundedRectangle(cornerRadius: 14))
  }
}
