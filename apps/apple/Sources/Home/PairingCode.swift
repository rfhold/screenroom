import CoreImage
import SwiftUI

struct PairingCode: View {
    let address: String
    let code: String

    private var image: CGImage? {
        guard let payload = PairingLink.payload(address: address, code: code),
              let filter = CIFilter(name: "CIQRCodeGenerator") else { return nil }
        filter.setValue(Data(payload.utf8), forKey: "inputMessage")
        filter.setValue("M", forKey: "inputCorrectionLevel")
        guard let output = filter.outputImage else { return nil }
        let bounds = output.extent.insetBy(dx: -4, dy: -4)
        let background = CIImage(color: .white).cropped(to: bounds)
        return CIContext().createCGImage(output.composited(over: background), from: bounds)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: ScreenroomTheme.gap) {
            if let image {
                Text("Scan with your phone, then confirm the code.")
                Image(decorative: image, scale: 1)
                    .interpolation(.none).resizable().aspectRatio(contentMode: .fit)
                    .frame(maxWidth: 224 * ScreenroomTheme.scale)
                    .privacySensitive()
                Text("Or open this address and enter the code:")
            } else {
                Text("Open this address and enter the code:")
            }
            Text(address).font(ScreenroomTheme.body).privacySensitive()
            Text(code).font(ScreenroomTheme.heading.monospaced()).privacySensitive()
        }
    }
}
