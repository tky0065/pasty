// Icône d'app PROVISOIRE de pasty (le logo définitif fait l'objet de l'issue #16).
//
// Dessine l'icône en vecteur avec CoreGraphics, à la taille demandée, sur la grille
// des icônes macOS (toile 1024, corps 824 × 824 décalé de 100, ombre portée douce).
// Le motif reprend le glyphe de la barre des menus (crates/platform/src/menu_bar.rs) :
// une planchette de presse-papiers avec sa pince, ici en couleur, avec des lignes de
// texte copié.
//
// Usage : make-icon <taille-px> <sortie.png>   (voir scripts/make-icon.sh)

import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

func color(_ hex: UInt32, _ alpha: CGFloat = 1) -> CGColor {
    CGColor(
        srgbRed: CGFloat((hex >> 16) & 0xFF) / 255,
        green: CGFloat((hex >> 8) & 0xFF) / 255,
        blue: CGFloat(hex & 0xFF) / 255,
        alpha: alpha)
}

/// Rectangle exprimé en coordonnées de la toile 1024, origine en haut à gauche.
func rect(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat) -> CGRect {
    CGRect(x: x, y: 1024 - y - h, width: w, height: h)
}

func roundedPath(_ r: CGRect, _ radius: CGFloat) -> CGPath {
    CGPath(roundedRect: r, cornerWidth: radius, cornerHeight: radius, transform: nil)
}

func draw(in ctx: CGContext, size: Int) {
    let scale = CGFloat(size) / 1024
    ctx.scaleBy(x: scale, y: scale)
    // Les ombres ne suivent pas la matrice de transformation : on les met à l'échelle.
    func shadow(dy: CGFloat, blur: CGFloat, alpha: CGFloat) {
        ctx.setShadow(
            offset: CGSize(width: 0, height: -dy * scale), blur: blur * scale,
            color: color(0x000000, alpha))
    }

    // Corps : squircle sarcelle en léger dégradé vertical, avec ombre portée.
    let body = roundedPath(rect(100, 100, 824, 824), 185)
    ctx.saveGState()
    shadow(dy: 12, blur: 24, alpha: 0.28)
    ctx.addPath(body)
    ctx.setFillColor(color(0x1A7468))
    ctx.fillPath()
    ctx.restoreGState()

    ctx.saveGState()
    ctx.addPath(body)
    ctx.clip()
    let gradient = CGGradient(
        colorsSpace: CGColorSpace(name: CGColorSpace.sRGB),
        colors: [color(0x2EA394), color(0x1A7468)] as CFArray,
        locations: [0, 1])!
    ctx.drawLinearGradient(
        gradient, start: CGPoint(x: 512, y: 924), end: CGPoint(x: 512, y: 100), options: [])
    ctx.restoreGState()

    // Planchette crème.
    ctx.saveGState()
    shadow(dy: 10, blur: 20, alpha: 0.22)
    ctx.addPath(roundedPath(rect(292, 262, 440, 560), 52))
    ctx.setFillColor(color(0xFFF9EF))
    ctx.fillPath()
    ctx.restoreGState()

    // Lignes de texte copié.
    ctx.setFillColor(color(0x9CCFC7))
    for (index, width) in [300, 300, 300, 190].enumerated() {
        let y = 440 + CGFloat(index) * 74
        ctx.addPath(roundedPath(rect(362, y, CGFloat(width), 34), 17))
        ctx.fillPath()
    }

    // Pince : languette arrondie et plaque, avec un œillet.
    // Calque de transparence : une seule ombre pour l'ensemble, l'œillet reste ajouré.
    ctx.saveGState()
    shadow(dy: 6, blur: 12, alpha: 0.25)
    ctx.beginTransparencyLayer(auxiliaryInfo: nil)
    ctx.setFillColor(color(0x1F3B37))
    ctx.addPath(roundedPath(rect(392, 214, 240, 100), 30))
    ctx.fillPath()
    ctx.addEllipse(in: rect(452, 154, 120, 120))
    ctx.addEllipse(in: rect(492, 174, 40, 40))  // œillet, au-dessus de la plaque
    ctx.fillPath(using: .evenOdd)
    ctx.endTransparencyLayer()
    ctx.restoreGState()
}

let arguments = CommandLine.arguments
guard arguments.count == 3, let size = Int(arguments[1]), size > 0 else {
    FileHandle.standardError.write("usage : make-icon <taille-px> <sortie.png>\n".data(using: .utf8)!)
    exit(2)
}
guard
    let ctx = CGContext(
        data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: 0,
        space: CGColorSpace(name: CGColorSpace.sRGB)!,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
else { exit(1) }
draw(in: ctx, size: size)
let url = URL(fileURLWithPath: arguments[2]) as CFURL
guard let image = ctx.makeImage(),
    let destination = CGImageDestinationCreateWithURL(url, UTType.png.identifier as CFString, 1, nil)
else { exit(1) }
CGImageDestinationAddImage(destination, image, nil)
exit(CGImageDestinationFinalize(destination) ? 0 : 1)
