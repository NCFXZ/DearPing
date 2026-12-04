import AppKit
import ImageIO
import UniformTypeIdentifiers
func heart(_ x:CGFloat,_ y:CGFloat) -> CGPath {
 let p=CGMutablePath(); p.move(to:CGPoint(x:x+300,y:y+96))
 p.addCurve(to:CGPoint(x:x+438,y:y), control1:CGPoint(x:x+324,y:y+42),control2:CGPoint(x:x+372,y:y))
 p.addCurve(to:CGPoint(x:x+600,y:y+180), control1:CGPoint(x:x+522,y:y),control2:CGPoint(x:x+600,y:y+72))
 p.addCurve(to:CGPoint(x:x+327,y:y+489), control1:CGPoint(x:x+600,y:y+312),control2:CGPoint(x:x+384,y:y+438))
 p.addQuadCurve(to:CGPoint(x:x+273,y:y+489),control:CGPoint(x:x+300,y:y+513))
 p.addCurve(to:CGPoint(x:x,y:y+180),control1:CGPoint(x:x+216,y:y+438),control2:CGPoint(x:x,y:y+312))
 p.addCurve(to:CGPoint(x:x+162,y:y),control1:CGPoint(x:x,y:y+72),control2:CGPoint(x:x+78,y:y))
 p.addCurve(to:CGPoint(x:x+300,y:y+96),control1:CGPoint(x:x+228,y:y),control2:CGPoint(x:x+276,y:y+42))
 p.closeSubpath(); return p
}
// These are the original menu-logo paths, including the 70-unit separation.
// Export all masks on the same canvas: the DND composition changes no outline.
func render(back: Bool, front: Bool) -> CGImage {
 let pixels = 36
 let ctx = CGContext(data:nil,width:pixels,height:pixels,bitsPerComponent:8,bytesPerRow:0,
   space:CGColorSpaceCreateDeviceRGB(),bitmapInfo:CGImageAlphaInfo.premultipliedLast.rawValue)!
 ctx.scaleBy(x:CGFloat(pixels)/1024,y:CGFloat(pixels)/1024)
 ctx.translateBy(x:0,y:1024);ctx.scaleBy(x:1,y:-1)
 let foreground = heart(312,352)
 if back {
  ctx.setFillColor(CGColor(gray:0,alpha:1));ctx.addPath(heart(110,162));ctx.fillPath()
  ctx.setBlendMode(.clear);ctx.addPath(foreground);ctx.setLineWidth(70)
  ctx.setLineJoin(.round);ctx.drawPath(using:.fillStroke)
 }
 if front {
  ctx.setBlendMode(.normal);ctx.setFillColor(CGColor(gray:0,alpha:1))
  ctx.addPath(foreground);ctx.fillPath()
 }
 return ctx.makeImage()!
}
func write(_ image: CGImage, _ url: URL) {
 let out=CGImageDestinationCreateWithURL(url as CFURL,UTType.png.identifier as CFString,1,nil)!
 CGImageDestinationAddImage(out,image,nil);precondition(CGImageDestinationFinalize(out))
}
precondition(CommandLine.arguments.count == 2, "Usage: export-menu-icon menu-template.png")
let url=URL(fileURLWithPath:CommandLine.arguments[1])
let base=render(back:true,front:true),rear=render(back:true,front:false),front=render(back:false,front:true)
write(base,url)
write(rear,url.deletingLastPathComponent().appendingPathComponent("menu-back-template.png"))
write(front,url.deletingLastPathComponent().appendingPathComponent("menu-front-template.png"))
let baseData=base.dataProvider!.data!,rearData=rear.dataProvider!.data!,frontData=front.dataProvider!.data!
let baseBytes=CFDataGetBytePtr(baseData)!
let rearBytes=CFDataGetBytePtr(rearData)!
let frontBytes=CFDataGetBytePtr(frontData)!
var maximumError=0,overlappingPixels=0
for y in 0..<base.height { for x in 0..<base.width {
 let index=y*base.bytesPerRow+x*4+3
 let b=Int(baseBytes[index]),r=Int(rearBytes[index]),f=Int(frontBytes[index])
 maximumError=max(maximumError,abs(b-(r+f-r*f/255)))
 if r>0 && f>0 {overlappingPixels += 1}
} }
precondition(maximumError <= 1, "Split masks changed the original outline")
print("menuMask pixels=36 originalOutlinePreserved=1 alphaUnionMaxError=\(maximumError) overlappingPixels=\(overlappingPixels)")
