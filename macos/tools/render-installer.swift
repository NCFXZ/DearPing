// Render only the local static installer artwork, using an ephemeral WebKit store.
import AppKit
import WebKit
import ImageIO
import UniformTypeIdentifiers

final class InstallerRenderer: NSObject, WKNavigationDelegate {
    let output: URL
    let width: Int
    let height: Int
    var window: NSWindow!
    var web: WKWebView!
    init(html: URL, output: URL, width: Int, height: Int) {
        self.output=output; self.width=width; self.height=height
        super.init()
        let configuration=WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        web=WKWebView(frame:NSRect(x:0,y:0,width:width,height:height),configuration:configuration)
        web.navigationDelegate=self
        window=NSWindow(contentRect:web.frame,styleMask:.borderless,backing:.buffered,defer:false)
        window.isReleasedWhenClosed=false;window.contentView=web
        // The static renderer never opens a visible window or takes focus.
        window.orderOut(nil)
        web.loadFileURL(html,allowingReadAccessTo:html.deletingLastPathComponent())
    }
    func fail(_ message: String) -> Never { fputs("Installer render: \(message)\n",stderr);exit(1) }
    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) { fail(error.localizedDescription) }
    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        web.callAsyncJavaScript("""
            const center = element => {
              const box = element.getBoundingClientRect();
              return {x:box.x + box.width / 2, y:box.y + box.height / 2};
            };
            return {width:innerWidth,height:innerHeight,overflow:document.body.scrollWidth>innerWidth||document.body.scrollHeight>innerHeight,
              imageCount:document.images.length,visibleTextLength:document.body.innerText.trim().length,
              arrowCount:document.querySelectorAll('body svg').length,arrow:center(document.querySelector('.arrow svg')),
              slots:[...document.querySelectorAll('.slot')].map(element=>({id:element.id,...center(element)}))};
            """,arguments:[:],in:nil,in:.page) { result in
            switch result {
            case .failure(let error):self.fail(error.localizedDescription)
            case .success(let value):
                guard let metrics=value as? [String:Any],metrics["width"] as? Int==self.width,metrics["height"] as? Int==self.height,
                  metrics["overflow"] as? Bool==false,metrics["imageCount"] as? Int==0,metrics["arrowCount"] as? Int==1,
                  metrics["visibleTextLength"] as? Int==0 else {self.fail("Expected a text-free background containing a single arrow: \(value)")}
                let configuration=WKSnapshotConfiguration();configuration.afterScreenUpdates=true
                self.web.takeSnapshot(with:configuration) { image,error in
                    guard let image=image,let cg=image.cgImage(forProposedRect:nil,context:nil,hints:nil) else {self.fail(error?.localizedDescription ?? "No snapshot")}
                    // Keep the artwork sharp at its declared size on Retina displays.
                    // PNG DPI metadata makes Finder draw the 2x raster at 1x size.
                    guard let context=CGContext(data:nil,width:self.width*2,height:self.height*2,bitsPerComponent:8,bytesPerRow:self.width*8,
                       space:CGColorSpace(name:CGColorSpace.sRGB)!,bitmapInfo:CGImageAlphaInfo.premultipliedLast.rawValue) else {self.fail("No bitmap context")}
                    context.interpolationQuality = .high
                    context.draw(cg,in:CGRect(x:0,y:0,width:self.width*2,height:self.height*2))
                    guard let outputImage=context.makeImage(),let destination=CGImageDestinationCreateWithURL(self.output as CFURL,UTType.png.identifier as CFString,1,nil) else {self.fail("No PNG destination")}
                    CGImageDestinationAddImage(destination,outputImage,[kCGImagePropertyDPIWidth:144,kCGImagePropertyDPIHeight:144] as CFDictionary)
                    guard CGImageDestinationFinalize(destination) else {self.fail("PNG write failed")}
                    guard let check=NSImage(contentsOf:self.output),abs(check.size.width-CGFloat(self.width))<0.1,
                       abs(check.size.height-CGFloat(self.height))<0.1 else {self.fail("Retina PNG logical size mismatch")}
                    var reported=metrics
                    reported["pixelWidth"]=self.width*2;reported["pixelHeight"]=self.height*2;reported["dpi"]=144
                    let data=try! JSONSerialization.data(withJSONObject:reported,options:[.prettyPrinted,.sortedKeys])
                    try! data.write(to:self.output.deletingPathExtension().appendingPathExtension("json"))
                    self.window.orderOut(nil);print("Rendered \(self.width)×\(self.height): \(self.output.path)");exit(0)
                }
            }
        }
    }
}
guard CommandLine.arguments.count==5,let width=Int(CommandLine.arguments[3]),let height=Int(CommandLine.arguments[4]),width>0,height>0 else {fatalError("Usage: render-installer html output.png width height")}
_ = NSApplication.shared
NSApp.setActivationPolicy(.accessory)
let renderer=InstallerRenderer(html:URL(fileURLWithPath:CommandLine.arguments[1]),output:URL(fileURLWithPath:CommandLine.arguments[2]),width:width,height:height)
DispatchQueue.main.asyncAfter(deadline:.now()+20) {renderer.fail("Timed out")}
NSApp.run()
