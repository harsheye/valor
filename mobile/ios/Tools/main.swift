import CoreImage
import Foundation

// Print a PNG to stdout. Encode only the LAN address, never a password or token.
guard CommandLine.arguments.count == 2,
  let url = try? ShareClient.address(CommandLine.arguments[1]),
  let host = url.host, let port = url.port
else {
  FileHandle.standardError.write(Data("Expected a LAN address such as 192.168.1.10:9472\n".utf8))
  exit(1)
}
let qr = CIFilter(
  name: "CIQRCodeGenerator", parameters: ["inputMessage": Data("\(host):\(port)".utf8)])!
  .outputImage!
let canvas = CIImage(color: .white).cropped(to: qr.extent.insetBy(dx: -4, dy: -4))
let image = qr.composited(over: canvas).transformed(by: CGAffineTransform(scaleX: 16, y: 16))
let context = CIContext()
let png = context.pngRepresentation(
  of: image, format: .RGBA8, colorSpace: CGColorSpaceCreateDeviceRGB())!
FileHandle.standardOutput.write(png)
