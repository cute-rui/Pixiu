// Draw the same mark as the NSH header and Android launcher at each native scale.
import AppKit
let mac = CommandLine.arguments[1] == "mac"
let root = URL(fileURLWithPath: CommandLine.arguments[2])
func draw(_ size: Int, _ file: URL) throws {
    let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: size, pixelsHigh: size,
        bitsPerSample: 8, samplesPerPixel: mac ? 4 : 3, hasAlpha: mac, isPlanar: false,
        colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)!
    let ctx = NSGraphicsContext.current!.cgContext
    ctx.translateBy(x:0,y:CGFloat(size))
    let scale = CGFloat(size)/64
    ctx.scaleBy(x:scale,y:-scale)
    ctx.setFillColor(CGColor(red:0.071,green:0.184,blue:0.192,alpha:1))
    let box = CGRect(x:0, y:0, width:64, height:64)
    if mac {
        ctx.translateBy(x:5,y:5)
        ctx.scaleBy(x:54.0/64,y:54.0/64)
        ctx.addPath(CGPath(roundedRect:box, cornerWidth:14, cornerHeight:14, transform:nil))
        ctx.fillPath()
    } else { ctx.fill(box) }
    ctx.setFillColor(CGColor(red:0.6,green:0.941,blue:0.78,alpha:1))
    ctx.move(to:CGPoint(x:13,y:15))
    for (x,y) in [(39,15),(51,27),(51,35),(40,46),(30,46),(30,37),(36,37),(42,31),(35,24),(13,24)] {
        ctx.addLine(to:CGPoint(x:x,y:y))
    }
    ctx.closePath()
    ctx.fillPath()
    ctx.fill(CGRect(x:18,y:30,width:9,height:21))
    NSGraphicsContext.restoreGraphicsState()
    try bitmap.representation(using:.png, properties:[:])!.write(to:file)
}
if mac {
    let dir=FileManager.default.temporaryDirectory.appendingPathComponent("Pixiu.iconset")
    try FileManager.default.createDirectory(at:dir,withIntermediateDirectories:true)
    for side in [16,32,128,256,512] {
        try draw(side,dir.appendingPathComponent("icon_\(side)x\(side).png"))
        try draw(side*2,dir.appendingPathComponent("icon_\(side)x\(side)@2x.png"))
    }
    let process=Process()
    process.executableURL=URL(fileURLWithPath:"/usr/bin/iconutil")
    process.arguments=["-c","icns",dir.path,"-o",root.appendingPathComponent("Pixiu.icns").path]
    try process.run()
    process.waitUntilExit()
    exit(process.terminationStatus)
} else {
    let dir=root.appendingPathComponent("Assets.xcassets/AppIcon.appiconset")
    try FileManager.default.createDirectory(at:dir,withIntermediateDirectories:true)
    try draw(1024,dir.appendingPathComponent("Icon.png"))
    let info = #"{"images":[{"filename":"Icon.png","idiom":"universal","platform":"ios","size":"1024x1024"}],"info":{"author":"xcode","version":1}}"#
    try Data(info.utf8).write(to:dir.appendingPathComponent("Contents.json"))
    try Data(#"{"info":{"author":"xcode","version":1}}"#.utf8).write(to:dir.deletingLastPathComponent().appendingPathComponent("Contents.json"))
}
