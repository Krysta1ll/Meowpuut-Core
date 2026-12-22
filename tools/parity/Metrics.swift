import Foundation
import Metal

private final class MetricDevice {
    let device: MTLDevice
    let queue: MTLCommandQueue
    let pipeline: MTLComputePipelineState

    init(path: String) throws {
        guard let gpu = MTLCreateSystemDefaultDevice(), gpu.name.hasPrefix("Apple M"), let q = gpu.makeCommandQueue() else {
            throw NSError(domain: "Apple M4 Metal device unavailable", code: 1)
        }
        device = gpu
        queue = q
        let source = try String(contentsOfFile: path, encoding: .utf8)
        let options = MTLCompileOptions()
        options.mathMode = .safe
        let library = try gpu.makeLibrary(source: source, options: options)
        pipeline = try gpu.makeComputePipelineState(function: library.makeFunction(name: "measure")!)
    }
}

private final class Pair {
    let device: MetricDevice
    let inputs: [MTLBuffer]
    let output: MTLBuffer
    let width: UInt32
    let passes: UInt32

    init?(_ gpu: MetricDevice, _ a: UnsafeRawPointer, _ b: UnsafeRawPointer, _ mask: UnsafeRawPointer,
          _ width: UInt32, _ height: UInt32, _ opaque: Bool) {
        device = gpu
        self.width = width
        passes = opaque ? 1 : 2
        let count = Int(width)*Int(height)
        guard let left=gpu.device.makeBuffer(bytes:a,length:count*4,options:.storageModeShared),
              let right=gpu.device.makeBuffer(bytes:b,length:count*4,options:.storageModeShared),
              let keep=gpu.device.makeBuffer(bytes:mask,length:count,options:.storageModeShared),
              let out=gpu.device.makeBuffer(length:count*8,options:.storageModeShared) else { return nil }
        inputs=[left,right,keep]
        output=out
    }
}

@_cdecl("measure_device")
public func measureDevice(_ path: UnsafePointer<CChar>) -> UnsafeMutableRawPointer? {
    do { return Unmanaged.passRetained(try MetricDevice(path: String(cString:path))).toOpaque() }
    catch { fputs("Metal metric initialization failed: \(error)\n", stderr); return nil }
}

@_cdecl("measure_pair")
public func measurePair(_ handle: UnsafeMutableRawPointer, _ a: UnsafeRawPointer, _ b: UnsafeRawPointer,
                        _ mask: UnsafeRawPointer, _ w: UInt32, _ h: UInt32, _ opaque: Bool) -> UnsafeMutableRawPointer? {
    let gpu=Unmanaged<MetricDevice>.fromOpaque(handle).takeUnretainedValue()
    guard let pair=Pair(gpu,a,b,mask,w,h,opaque) else { return nil }
    return Unmanaged.passRetained(pair).toOpaque()
}

@_cdecl("measure_region")
public func measureRegion(_ handle: UnsafeMutableRawPointer,_ x: UInt32,_ y: UInt32,
                          _ w: UInt32,_ h: UInt32) -> UnsafeMutableRawPointer? {
    let pair=Unmanaged<Pair>.fromOpaque(handle).takeUnretainedValue()
    let gpu=pair.device
    guard let command=gpu.queue.makeCommandBuffer(), let enc=command.makeComputeCommandEncoder() else { return nil }
    enc.setComputePipelineState(gpu.pipeline)
    for (i,buffer) in pair.inputs.enumerated() { enc.setBuffer(buffer,offset:0,index:i) }
    enc.setBuffer(pair.output,offset:0,index:3)
    var region=SIMD4(x,y,w,h), options=SIMD2(pair.width,pair.passes)
    enc.setBytes(&region,length:16,index:4)
    enc.setBytes(&options,length:8,index:5)
    enc.dispatchThreads(MTLSize(width:Int(w),height:Int(h),depth:1),
                        threadsPerThreadgroup:MTLSize(width:gpu.pipeline.threadExecutionWidth,height:4,depth:1))
    enc.endEncoding()
    command.commit()
    command.waitUntilCompleted()
    if let error=command.error { fputs("Metal measurement failed: \(error)\n", stderr); return nil }
    return pair.output.contents()
}

@_cdecl("measure_finish")
public func measureFinish(_ handle: UnsafeMutableRawPointer) {
    Unmanaged<Pair>.fromOpaque(handle).release()
}
