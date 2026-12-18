import Foundation
import Security

enum SessionStore {
  static var query: [String: Any] {
    [
      kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: "Valor.Share",
      kSecAttrAccount as String: "session",
    ]
  }
  static func check(_ status: OSStatus) throws {
    guard status == errSecSuccess else {
      throw NSError(domain: NSOSStatusErrorDomain, code: Int(status))
    }
  }
  static func load() throws -> ShareSession? {
    var attributes = query
    attributes[kSecReturnData as String] = true
    var result: CFTypeRef?
    let status = SecItemCopyMatching(attributes as CFDictionary, &result)
    if status == errSecItemNotFound { return nil }
    try check(status)
    guard let data = result as? Data else { throw ShareError.invalid }
    return try JSONDecoder().decode(ShareSession.self, from: data)
  }
  static func save(_ session: ShareSession) throws {
    let values: [String: Any] = [
      kSecValueData as String: try JSONEncoder().encode(session),
      kSecAttrAccessible as String: kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
    ]
    let status = SecItemUpdate(query as CFDictionary, values as CFDictionary)
    if status == errSecItemNotFound {
      try check(SecItemAdd(query.merging(values) { _, new in new } as CFDictionary, nil))
    } else {
      try check(status)
    }
  }
  static func clear() throws {
    let status = SecItemDelete(query as CFDictionary)
    if status != errSecItemNotFound { try check(status) }
  }
}
