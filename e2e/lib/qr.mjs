// ペアリング URI を QR の PNG にする（CLI の `pair --qr` 用）。

import QRCode from 'qrcode'

export async function writePairingQr(uri, filePath) {
  await QRCode.toFile(filePath, uri, {
    type: 'png',
    errorCorrectionLevel: 'M',
    margin: 4,
    width: 512,
  })
  return filePath
}
