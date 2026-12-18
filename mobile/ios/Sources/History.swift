import Combine
import Foundation

@MainActor final class History: ObservableObject {
  private struct Record: Codable {
    let mark: WatchMark
    let pending: Bool
  }
  private let defaults: UserDefaults
  private let device: String
  private let loadedAt = Date().timeIntervalSince1970
  private let legacy: [String: [Double]]
  @Published private var records: [String: Record]
  @Published private(set) var syncing = false
  @Published private(set) var status: String?
  var pending: Int { records.values.filter { $0.pending }.count }
  init(defaults: UserDefaults = .standard) {
    self.defaults = defaults
    device = defaults.string(forKey: "valor.device") ?? UUID().uuidString
    defaults.set(device, forKey: "valor.device")
    records =
      (try? JSONDecoder().decode(
        [String: Record].self, from: defaults.data(forKey: "valor.history.v2") ?? Data())) ?? [:]
    legacy = defaults.dictionary(forKey: "valor.watch.v1") as? [String: [Double]] ?? [:]
  }
  private func key(_ item: Media) -> String { (item.origin ?? "local") + "|" + item.id }
  func position(_ item: Media) -> Double {
    if let mark = records[key(item)]?.mark { return mark.completed ? 0 : mark.seconds }
    return legacy[item.id]?.first ?? (item.completed ? 0 : max(0, item.position_secs))
  }
  func date(_ item: Media) -> Double {
    if let mark = records[key(item)]?.mark { return Double(mark.modified) / 1000 }
    return legacy[item.id]?.last ?? (loadedAt - Double(item.updated_age_seconds ?? Int.max))
  }
  private func persist() {
    defaults.set(try? JSONEncoder().encode(records), forKey: "valor.history.v2")
  }
  func save(_ item: Media, _ seconds: Double, completed: Bool = false) {
    guard seconds.isFinite else { return }
    let id = key(item)
    let now = Int64(Date().timeIntervalSince1970 * 1000)
    let stamp = max(now, (records[id]?.mark.modified ?? 0) + 1)
    let mark = WatchMark(seconds: max(0, seconds), completed: completed, modified: stamp)
    records[id] = Record(mark: mark, pending: item.origin != nil)
    persist()
  }
  func sync(_ session: ShareSession, _ items: [Media], full: Bool = false) async {
    guard !syncing else { return }
    syncing = true
    defer { syncing = false }
    let ids = items.filter {
      $0.origin == session.scope && $0.kind != "music"
        && (full || records[key($0)]?.pending == true)
    }.map(\.id)
    guard !ids.isEmpty else { return }
    let prefix = session.scope + "|"
    do {
      for start in stride(from: 0, to: ids.count, by: 128) {
        try Task.checkCancellation()
        let chunk = Array(ids[start..<min(start + 128, ids.count)])
        var updates: [String: WatchMark] = [:]
        for id in chunk {
          if let entry = records[prefix + id], entry.pending { updates[id] = entry.mark }
        }
        let reply = try await ShareClient.progress(
          session, device: device, ids: chunk, updates: updates)
        var next = records
        for id in chunk {
          guard let mark = reply[id], mark.modified >= (records[prefix + id]?.mark.modified ?? 0)
          else { continue }
          next[prefix + id] = Record(mark: mark, pending: false)
        }
        if reply.isEmpty { continue }
        records = next
        persist()
      }
      status = pending == 0 ? "Watch progress synced" : "Some progress is waiting for its server."
    } catch { status = "Sync unavailable. Progress saved on this device." }
  }
}
