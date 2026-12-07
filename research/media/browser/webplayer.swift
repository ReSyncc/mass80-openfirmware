// webplayer <page.html> [seconds]: the test page in a WKWebView (WebKit, Safari's engine) inside this
// process, autoplay allowed, in an offscreen window. A stand-in for Safari that does not launch the user's
// Safari: shows whether WebKit forwards Media Session metadata to the OS now-playing service for its host.
import AppKit
import WebKit

setvbuf(stdout, nil, _IOLBF, 0)
let args = CommandLine.arguments
guard args.count >= 2 else { print("usage: webplayer <page.html> [seconds]"); exit(2) }
let page = URL(fileURLWithPath: args[1])
let lifetime = args.count >= 3 ? Double(args[2]) ?? 60 : 60

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let cfg = WKWebViewConfiguration()
cfg.mediaTypesRequiringUserActionForPlayback = []
let web = WKWebView(frame: NSRect(x: 0, y: 0, width: 320, height: 240), configuration: cfg)
// Offscreen but "in a window", so WebKit treats the page as visible.
let win = NSWindow(contentRect: NSRect(x: -10000, y: -10000, width: 320, height: 240), styleMask: [.borderless], backing: .buffered, defer: false)
win.contentView = web
win.orderBack(nil)
web.loadFileURL(page, allowingReadAccessTo: page.deletingLastPathComponent())
Timer.scheduledTimer(withTimeInterval: 2, repeats: true) { _ in
    web.evaluateJavaScript("document.title") { r, _ in print("webplayer: title = \(r ?? "-")") }
}
DispatchQueue.main.asyncAfter(deadline: .now() + lifetime) { exit(0) }
app.run()
