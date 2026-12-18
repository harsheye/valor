import CryptoKit
import Foundation

enum ShareError: LocalizedError {
  case address, denied, invalid
  case status(Int)
  var errorDescription: String? {
    switch self {
    case .address: return "Enter a private IPv4 address or a .local hostname and a valid port."
    case .denied: return "Sign in again. Check your share credentials or ask the host for access."
    case .invalid: return "Valor could not verify the server response."
    case .status(let code): return "Server returned HTTP \(code). Try again later."
    }
  }
}

struct ShareSession: Codable {
  let base: URL
  let token: String
  let key: Data
  var account: String? = nil
  var scope: String { base.absoluteString + "#" + (account ?? "") }
}

struct Catalog: Decodable {
  struct Item: Codable, Identifiable, Hashable {
    let folder: String?
    let quality_ladder: [String]?
    let media_kind, series_name, episode_title, container, video_codec, audio_codec: String?
    let season_number, episode_number, year, height: Int?
    let duration_secs, position_secs: Double
    let completed: Bool
    let updated_age_seconds: Int?
    let genres: [String]?
    let tmdb_rating: Double?
    var stream_path, thumb_path: String
    var direct_stream_path, hls_stream_path, detail_path: String?
    var origin: String? = nil
    var localFile: URL? = nil
    let fingerprint, title, kind: String
    var id: String { fingerprint }
  }
  let server_name: String
  var items: [Item]
}

private final class NoRedirect: NSObject, URLSessionTaskDelegate {
  func urlSession(
    _ session: URLSession, task: URLSessionTask,
    willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
    completionHandler: @escaping (URLRequest?) -> Void
  ) {
    completionHandler(nil)
  }
}

enum ShareClient {
  static let network = URLSession(
    configuration: .ephemeral, delegate: NoRedirect(), delegateQueue: nil)

  static func address(_ input: String) throws -> URL {
    let text = input.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    let raw = text.hasPrefix("http://") ? String(text.dropFirst(7)) : text
    let parts = raw.split(separator: ":", omittingEmptySubsequences: false)
    guard parts.count <= 2, let port = UInt16(parts.count == 2 ? String(parts[1]) : "9472"),
      port > 0
    else { throw ShareError.address }
    let host = String(parts[0])
    let octets = host.split(separator: ".").compactMap { UInt8($0) }
    let localIP =
      octets.count == 4 && octets.map(String.init).joined(separator: ".") == host
      && (octets[0] == 10 || octets[0] == 127 || (octets[0] == 192 && octets[1] == 168)
        || (octets[0] == 172 && (16...31).contains(octets[1])))
    let localName =
      host.range(of: #"^[a-z0-9][a-z0-9-]{0,62}\.local$"#, options: .regularExpression) != nil
    guard localIP || localName, let url = URL(string: "http://\(host):\(port)/api/valor") else {
      throw ShareError.address
    }
    return url
  }

  private struct Handshake: Decodable { let key_id, server_pubkey: String }
  private struct Grant: Decodable { let token: String }
  private struct Envelope: Decodable {
    let encrypted: Bool
    let aad: String?
    let nonce, ciphertext: Data
    func open<T: Decodable>(_ type: T.Type, key: SymmetricKey, aad: String) throws -> T {
      guard encrypted, nonce.count == 12, ciphertext.count >= 16 else { throw ShareError.invalid }
      let box = try ChaChaPoly.SealedBox(combined: nonce + ciphertext)
      let data = try ChaChaPoly.open(box, using: key, authenticating: Data(aad.utf8))
      return try JSONDecoder().decode(type, from: data)
    }
  }

  private static func request<T: Decodable>(
    _ type: T.Type, _ url: URL, body: Data? = nil, token: String? = nil
  ) async throws -> T {
    var req = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 20)
    if let body {
      req.httpMethod = "POST"
      req.httpBody = body
      req.setValue("application/json", forHTTPHeaderField: "Content-Type")
    }
    if let token {
      req.setValue(token, forHTTPHeaderField: "X-Valor-Token")
      req.setValue("chacha20-poly1305", forHTTPHeaderField: "X-Valor-Enc")
      // Require a live session even for servers with open rules.
      req.setValue("1", forHTTPHeaderField: "X-Valor-Delta")
    }
    let (data, response) = try await network.data(for: req)
    guard let http = response as? HTTPURLResponse else { throw ShareError.invalid }
    switch http.statusCode {
    case 200: return try JSONDecoder().decode(type, from: data)
    case 401, 403: throw ShareError.denied
    default: throw ShareError.status(http.statusCode)
    }
  }

  static func connect(_ base: URL, user: String, password: String) async throws -> ShareSession {
    let hello = try await request(Handshake.self, base.appending(path: "handshake"))
    guard let bytes = Data(base64Encoded: hello.server_pubkey) else { throw ShareError.invalid }
    let secret = Curve25519.KeyAgreement.PrivateKey()
    let shared = try secret.sharedSecretFromKeyAgreement(
      with: Curve25519.KeyAgreement.PublicKey(rawRepresentation: bytes))
    let key = shared.hkdfDerivedSymmetricKey(
      using: SHA256.self, salt: Data("valor-lan-share-salt-v1".utf8),
      sharedInfo: Data("valor-x25519-chacha20poly1305-v1".utf8), outputByteCount: 32)
    let credentials = try JSONEncoder().encode(["username": user, "password": password])
    let box = try ChaChaPoly.seal(credentials, using: key, authenticating: Data(hello.key_id.utf8))
    let body = try JSONEncoder().encode([
      "key_id": hello.key_id,
      "client_pubkey": secret.publicKey.rawRepresentation.base64EncodedString(),
      "nonce": Data(box.nonce).base64EncodedString(),
      "ciphertext": (box.ciphertext + box.tag).base64EncodedString(),
    ])
    let response = try await request(Envelope.self, base.appending(path: "auth"), body: body)
    guard let aad = response.aad else { throw ShareError.invalid }
    let grant = try response.open(Grant.self, key: key, aad: aad)
    guard grant.token == aad, !aad.isEmpty else { throw ShareError.invalid }
    return ShareSession(
      base: base, token: grant.token, key: key.withUnsafeBytes { Data($0) }, account: user)
  }

  static func catalog(_ session: ShareSession) async throws -> Catalog {
    let response = try await request(
      Envelope.self, session.base.appending(path: "items"), token: session.token)
    var result = try response.open(
      Catalog.self, key: SymmetricKey(data: session.key), aad: "valor-items-v1")
    for i in result.items.indices {
      result.items[i].localFile = nil
      result.items[i].origin = session.scope
    }
    return result
  }
}

struct WatchMark: Codable, Equatable {
  let seconds: Double
  let completed: Bool
  let modified: Int64
}

extension ShareClient {
  private struct Exchange: Encodable {
    let device: String
    let items: [String]
    let updates: [String: WatchMark]
  }
  static func progress(
    _ session: ShareSession, device: String, ids: [String], updates: [String: WatchMark]
  ) async throws -> [String: WatchMark] {
    let key = SymmetricKey(data: session.key)
    let data = try JSONEncoder().encode(Exchange(device: device, items: ids, updates: updates))
    let box = try ChaChaPoly.seal(
      data, using: key, authenticating: Data("valor-progress-write-v1".utf8))
    let body = try JSONEncoder().encode([
      "nonce": Data(box.nonce).base64EncodedString(),
      "ciphertext": (box.ciphertext + box.tag).base64EncodedString(),
    ])
    let reply = try await request(
      Envelope.self, session.base.appending(path: "progress"), body: body, token: session.token)
    return try reply.open([String: WatchMark].self, key: key, aad: "valor-progress-read-v1")
  }
}
