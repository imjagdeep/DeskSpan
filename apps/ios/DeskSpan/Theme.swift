// Made by packages/ui/build.mjs from theme.css. Don't edit.

import SwiftUI

enum Theme {
    static let bg = dynamic(0xFFF2F3F6, 0xFF0B0C0F)
    static let group = dynamic(0xFFFFFFFF, 0xFF15161B)
    static let well = dynamic(0xFFF4F5F8, 0xFF1C1D23)
    static let controlBorder = dynamic(0xFFD8DBE2, 0xFF31343C)
    static let text = dynamic(0xFF111217, 0xFFF3F4F6)
    static let text2 = dynamic(0xFF646976, 0xFF8B8F9A)
    static let text3 = dynamic(0xFF80858F, 0xFF6F737D)
    static let sep = dynamic(0xFFE8EAEF, 0xFF23252C)
    static let accent = dynamic(0xFF111217, 0xFFF3F4F6)
    static let accentText = dynamic(0xFFFFFFFF, 0xFF111217)
    static let lime = dynamic(0xFFDCF26A, 0xFFDCF26A)
    static let onLime = dynamic(0xFF111217, 0xFF111217)
    static let green = dynamic(0xFF08703F, 0xFF3CCF8E)
    static let greenSoft = dynamic(0x2412A066, 0x243CCF8E)
    static let orange = dynamic(0xFF835300, 0xFFF2B84B)
    static let orangeSoft = dynamic(0x24C27A00, 0x26F2B84B)
    static let red = dynamic(0xFFB3242A, 0xFFFF7A80)

    static let radius: CGFloat = 14
    static let radiusCard: CGFloat = 20

    private static func dynamic(_ light: UInt32, _ dark: UInt32) -> Color {
        Color(uiColor: UIColor { traits in
            let v = traits.userInterfaceStyle == .dark ? dark : light
            let part = { (shift: UInt32) in CGFloat((v >> shift) & 0xFF) / 255 }
            return UIColor(red: part(16), green: part(8), blue: part(0), alpha: part(24))
        })
    }
}
