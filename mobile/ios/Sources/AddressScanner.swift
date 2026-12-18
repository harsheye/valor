#if os(iOS)
  import SwiftUI
  import VisionKit
  import AVFoundation

  struct ScanButton: View {
    @Binding var host: String
    @Binding var message: String?
    @State private var scanning = false

    var body: some View {
      if DataScannerViewController.isSupported {
        Button {
          Task {
            guard await AVCaptureDevice.requestAccess(for: .video),
              DataScannerViewController.isAvailable
            else {
              message =
                "Camera unavailable. Allow camera access in Settings or enter the address manually."
              return
            }
            scanning = true
          }
        } label: {
          HStack {
            Glyph("qr_code_scanner")
            Text("Scan address code")
          }.frame(minHeight: 44)
        }
        .sheet(isPresented: $scanning) {
          NavigationStack {
            AddressScanner { value in
              scanning = false
              guard let value, (try? ShareClient.address(value)) != nil else {
                message = "Could not read a local Valor address. Try manual entry."
                return
              }
              host = value
              message = nil
            }
            .navigationTitle("Scan server address")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { Button("Cancel") { scanning = false } }
          }
        }
      }
    }
  }

  private struct AddressScanner: UIViewControllerRepresentable {
    let finish: (String?) -> Void

    @MainActor final class Coordinator: NSObject, DataScannerViewControllerDelegate {
      let finish: (String?) -> Void
      var completed = false
      init(_ finish: @escaping (String?) -> Void) { self.finish = finish }
      func dataScanner(
        _ dataScanner: DataScannerViewController, didAdd addedItems: [RecognizedItem],
        allItems: [RecognizedItem]
      ) {
        for case .barcode(let code) in addedItems where !completed {
          completed = true
          dataScanner.stopScanning()
          finish(code.payloadStringValue)
        }
      }
    }
    func makeCoordinator() -> Coordinator { Coordinator(finish) }
    func makeUIViewController(context: Context) -> DataScannerViewController {
      let scanner = DataScannerViewController(recognizedDataTypes: [.barcode(symbologies: [.qr])])
      scanner.delegate = context.coordinator
      Task { @MainActor in
        do { try scanner.startScanning() } catch { finish(nil) }
      }
      return scanner
    }
    func updateUIViewController(_ uiViewController: DataScannerViewController, context: Context) {}
    static func dismantleUIViewController(
      _ uiViewController: DataScannerViewController, coordinator: Coordinator
    ) {
      uiViewController.stopScanning()
    }
  }
#endif
