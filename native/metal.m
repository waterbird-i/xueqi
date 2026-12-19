#import "metal.h"
#import <ImageIO/ImageIO.h>

typedef struct {
    float w,h,px,time,amount,weather,spread,thaw,radius,pad;
} Uniforms;

typedef NS_ENUM(unsigned, Pass) { Cover, Pile, Normal, Glow, Ice, Frost, Dock, PassCount };
@interface XQResources : NSObject {
@public
    id<MTLDevice> device;
    id<MTLCommandQueue> queue;
    id<MTLRenderPipelineState> pipeline[PassCount];
    id<MTLDepthStencilState> writeDepth, readDepth, noDepth;
    id<MTLTexture> atlas;
    XQInk *ink;
}
@end

static id<MTLRenderPipelineState> makePipeline(id<MTLDevice> device,id<MTLLibrary> lib,Pass pass) {
    NSString *vertex[] = {@"cover",@"pile",@"sprite",@"sprite",@"screenQuad",@"screenQuad",@"screenQuad"};
    NSString *fragment[] = {@"emptyPixel",@"snow",@"textured",@"textured",@"iceField",@"frost",@"dock"};
    MTLRenderPipelineDescriptor *p = [MTLRenderPipelineDescriptor new];
    p.vertexFunction = [lib newFunctionWithName:vertex[pass]];
    p.fragmentFunction = [lib newFunctionWithName:fragment[pass]];
    if (!p.vertexFunction || !p.fragmentFunction) return nil;
    if (pass!=Ice) p.depthAttachmentPixelFormat = MTLPixelFormatDepth32Float;
    MTLRenderPipelineColorAttachmentDescriptor *c = p.colorAttachments[0];
    c.pixelFormat = MTLPixelFormatBGRA8Unorm;
    if (pass==Cover) c.writeMask = MTLColorWriteMaskNone;
    if (pass!=Cover && pass!=Ice) {
        c.blendingEnabled = YES;
        c.sourceRGBBlendFactor = c.sourceAlphaBlendFactor = pass==Dock ? MTLBlendFactorZero : MTLBlendFactorOne;
        c.destinationRGBBlendFactor = pass==Glow ? MTLBlendFactorOne : MTLBlendFactorOneMinusSourceAlpha;
        c.destinationAlphaBlendFactor = MTLBlendFactorOneMinusSourceAlpha;
    }
    NSError *error = nil;
    id<MTLRenderPipelineState> result = [device newRenderPipelineStateWithDescriptor:p error:&error];
    if (!result) NSLog(@"雪栖 Metal 管线失败 %@",error);
    return result;
}

@implementation XQResources
- (instancetype)initWithShader:(XQSlice)source atlas:(XQSlice)image {
    if (!(self=[super init])) return nil;
    device = MTLCreateSystemDefaultDevice();
    queue = [device newCommandQueue];
    if (!queue) return nil;
    NSString *code = [[NSString alloc] initWithBytes:source.data length:source.len encoding:NSUTF8StringEncoding];
    NSError *error = nil;
    id<MTLLibrary> lib = [device newLibraryWithSource:code options:nil error:&error];
    if (!lib) { NSLog(@"雪栖 Metal 编译失败 %@",error); return nil; }
    for (Pass i=0;i<PassCount;i++) {
        pipeline[i] = makePipeline(device,lib,i);
        if (!pipeline[i]) return nil;
    }
    MTLDepthStencilDescriptor *ds = [MTLDepthStencilDescriptor new];
    noDepth = [device newDepthStencilStateWithDescriptor:ds];
    ds.depthCompareFunction = MTLCompareFunctionLessEqual;
    readDepth = [device newDepthStencilStateWithDescriptor:ds];
    ds.depthWriteEnabled = YES;
    writeDepth = [device newDepthStencilStateWithDescriptor:ds];
    if (!noDepth || !readDepth || !writeDepth) return nil;
    MTLTextureDescriptor *td = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatRGBA8Unorm width:2048 height:1024 mipmapped:YES];
    td.storageMode = MTLStorageModePrivate;
    td.usage = MTLTextureUsageShaderRead;
    atlas = [device newTextureWithDescriptor:td];
    if (!atlas) return nil;
    @autoreleasepool {
        NSData *data = [NSData dataWithBytesNoCopy:(void *)image.data length:image.len freeWhenDone:NO];
        CGImageSourceRef src = CGImageSourceCreateWithData((__bridge CFDataRef)data,NULL);
        if (!src) return nil;
        CGImageRef cg = CGImageSourceCreateImageAtIndex(src,0,NULL);
        CFRelease(src);
        if (!cg) return nil;
        id<MTLBuffer> upload = [device newBufferWithLength:2048*1024*4 options:MTLResourceStorageModeShared];
        CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        CGContextRef ctx = CGBitmapContextCreate(upload.contents,2048,1024,8,8192,space,(CGBitmapInfo)kCGImageAlphaPremultipliedLast);
        CGColorSpaceRelease(space);
        if (!ctx || !upload) { CGImageRelease(cg); if (ctx) CGContextRelease(ctx); return nil; }
        CGContextDrawImage(ctx,CGRectMake(0,0,2048,1024),cg);
        CGImageRelease(cg);
        CGContextRelease(ctx);
        id<MTLCommandBuffer> cmd = [queue commandBuffer];
        id<MTLBlitCommandEncoder> blit = [cmd blitCommandEncoder];
        [blit copyFromBuffer:upload sourceOffset:0 sourceBytesPerRow:8192 sourceBytesPerImage:8192*1024
                  sourceSize:MTLSizeMake(2048,1024,1) toTexture:atlas destinationSlice:0 destinationLevel:0 destinationOrigin:MTLOriginMake(0,0,0)];
        [blit generateMipmapsForTexture:atlas];
        [blit endEncoding];
        [cmd commit];
        [cmd waitUntilCompleted];
        if (cmd.status!=MTLCommandBufferStatusCompleted) return nil;
    }
    ink = [XQInk new];
    return self;
}
@end

// 屏幕共用管线和图集。最后一块屏幕转回 WebKit 后不再持有设备资源。
static __weak XQResources *shared;
static void uniforms(id<MTLRenderCommandEncoder> e, Uniforms u) {
    [e setVertexBytes:&u length:sizeof(u) atIndex:1];
    [e setFragmentBytes:&u length:sizeof(u) atIndex:1];
}
static MTLRenderPassDescriptor *target(id<MTLTexture> texture) {
    MTLRenderPassDescriptor *p = [MTLRenderPassDescriptor renderPassDescriptor];
    p.colorAttachments[0].texture = texture;
    p.colorAttachments[0].loadAction = MTLLoadActionClear;
    p.colorAttachments[0].storeAction = MTLStoreActionStore;
    p.colorAttachments[0].clearColor = MTLClearColorMake(0,0,0,0);
    return p;
}
// 隔离试跑在窗口完成预热后暂扣可用缓冲，模拟系统合成器迟迟不归还它们。
static id<CAMetalDrawable> acquireDrawable(CAMetalLayer *layer, BOOL probe, BOOL trace) {
    if (probe) {
        @autoreleasepool {
            id<CAMetalDrawable> held = [layer nextDrawable];
            if (held) {
                dispatch_after(dispatch_time(DISPATCH_TIME_NOW,650*NSEC_PER_MSEC),
                               dispatch_get_global_queue(QOS_CLASS_USER_INITIATED,0),^{
                    fprintf(stderr,"XQ_RELEASE %d\n",held!=nil);
                });
            }
        }
    }
    double start = CACurrentMediaTime();
    id<CAMetalDrawable> drawable = nil;
    for (int attempt=0;attempt<3 && !drawable;attempt++) drawable = [layer nextDrawable];
    double end = CACurrentMediaTime();
    if (trace && (probe || end-start>.015))
        fprintf(stderr,"XQ_WAIT %.6f %.6f %d\n",start,end,NSThread.isMainThread);
    return drawable;
}
@implementation XQMetalView {
    BOOL _probed;
    dispatch_queue_t _acquire;
    XQResources *_r;
    CAMetalLayer *_metal;
    id<MTLTexture> _depth, _ice;
    CGSize _iceArea;
    BOOL _battery;
}
- (instancetype)initWithFrame:(NSRect)frame shader:(XQSlice)shader atlas:(XQSlice)image {
    if (!(self=[super initWithFrame:frame])) return nil;
    _r = shared ?: [[XQResources alloc] initWithShader:shader atlas:image];
    if (!_r) return nil;
    shared = _r;
    _acquire = dispatch_queue_create("xueqi.drawable", DISPATCH_QUEUE_SERIAL);
    _metal = [CAMetalLayer layer];
    _metal.device = _r->device;
    _metal.frame = self.bounds;
    _metal.pixelFormat = MTLPixelFormatBGRA8Unorm;
    _metal.maximumDrawableCount = 2;
    // Rust 已按屏幕刷新率限速。避免在主线程等待下一次垂直同步时又错过输入和下一帧。
    _metal.displaySyncEnabled = NO;
    _metal.opaque = NO;
    _metal.framebufferOnly = YES;
    _metal.allowsNextDrawableTimeout = YES;
    self.layer = _metal;
    self.wantsLayer = YES;
    return self;
}
- (BOOL)prepareIce:(id<MTLCommandBuffer>)cmd uniforms:(Uniforms)u battery:(BOOL)battery {
    CGSize size = CGSizeMake(u.w,u.h);
    if (_ice && CGSizeEqualToSize(size,_iceArea) && _battery==battery) return YES;
    _iceArea = size;
    _battery = battery;
    double scale = MIN(battery ? .65 : 1.,2048./MAX(u.w,u.h));
    MTLTextureDescriptor *td = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatBGRA8Unorm
        width:MAX(1,lround(u.w*scale)) height:MAX(1,lround(u.h*scale)) mipmapped:NO];
    td.storageMode = MTLStorageModePrivate;
    td.usage = MTLTextureUsageRenderTarget|MTLTextureUsageShaderRead;
    _ice = [_r->device newTextureWithDescriptor:td];
    if (!_ice) return NO;
    id<MTLRenderCommandEncoder> e = [cmd renderCommandEncoderWithDescriptor:target(_ice)];
    [e setRenderPipelineState:_r->pipeline[Ice]];
    uniforms(e,u);
    [e drawPrimitives:MTLPrimitiveTypeTriangleStrip vertexStart:0 vertexCount:4];
    [e endEncoding];
    return e!=nil;
}

- (void)submit:(const XQDraw *)f {
    double start = CACurrentMediaTime();
    // Rust 的临时切片只借到本次调用返回。先放对齐要求最高的 ranges，
    // 原作帧和整张动作表来自 include_bytes!，可直接引用静态数据。
    XQDraw copy = *f;
    XQSlice *parts[] = {&copy.ranges,&copy.occlusion,&copy.piles,
                        &copy.sprites[0],&copy.sprites[1],&copy.sprites[2],&copy.sprites[3]};
    size_t total = 0;
    for (size_t i=0;i<sizeof(parts)/sizeof(*parts);i++) total += parts[i]->len;
    NSMutableData *keep = [NSMutableData dataWithLength:total];
    uint8_t *dest = keep.mutableBytes;
    for (size_t i=0;i<sizeof(parts)/sizeof(*parts);i++) {
        XQSlice *part = parts[i];
        if (part->len) {
            memcpy(dest,part->data,part->len);
            part->data = dest;
            dest += part->len;
        } else part->data = NULL;
    }
    NSUInteger w = MAX(1,lround(f->w*f->dpr)), h = MAX(1,lround(f->h*f->dpr));
    if (_depth.width!=w || _depth.height!=h) {
        _metal.contentsScale = f->dpr;
        _metal.drawableSize = CGSizeMake(w,h);
        MTLTextureDescriptor *td = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatDepth32Float width:w height:h mipmapped:NO];
        td.usage = MTLTextureUsageRenderTarget;
        if ([_r->device supportsFamily:MTLGPUFamilyApple1]) {
            td.storageMode = MTLStorageModeMemoryless;
            _depth = [_r->device newTextureWithDescriptor:td];
        } else _depth = nil;
        if (!_depth) {
            td.storageMode = MTLStorageModePrivate;
            _depth = [_r->device newTextureWithDescriptor:td];
        }
        if (!_depth) { xq_metal_fail(); return; }
    }
    // 可读 drawable 只在隔离对照模式下启用。
    if (_metal.framebufferOnly == f->capture) _metal.framebufferOnly = !f->capture;
    BOOL probe = !_probed && f->seq >= 90 && xq_stall_probe();
    if (probe) _probed = YES;
    BOOL trace = xq_trace_wait();
    CAMetalLayer *layer = _metal;
    __weak XQMetalView *weakView = self;
    // 每屏至多一帧在途。工作队列只等待该屏的缓冲，不读窗口、共享图集或 Rust 状态。
    // 回主线程后先核对窗口身份，重建前排队的任务不能向新窗口提交或触发回退。
    dispatch_block_t acquire = ^{
        @autoreleasepool {
            id<CAMetalDrawable> drawable = acquireDrawable(layer,probe,trace);
            dispatch_async(dispatch_get_main_queue(),^{
                XQMetalView *view = weakView;
                if (!xq_metal_current(view)) return;
                [view encode:&copy drawable:drawable start:start width:w height:h];
                (void)keep;
            });
        }
    };
    if (f->drawDelay) dispatch_after(dispatch_time(DISPATCH_TIME_NOW,f->drawDelay*NSEC_PER_MSEC),_acquire,acquire);
    else dispatch_async(_acquire,acquire);
}
- (void)encode:(const XQDraw *)f drawable:(id<CAMetalDrawable>)drawable
         start:(double)start width:(NSUInteger)w height:(NSUInteger)h {
    id<MTLCommandBuffer> cmd = [_r->queue commandBuffer];
    if (!drawable || !cmd || drawable.texture.width!=w || drawable.texture.height!=h) { xq_metal_fail(); return; }
    XQResult result = {.epoch=f->epoch,.seq=f->seq,.width=(uint32_t)drawable.texture.width,.height=(uint32_t)drawable.texture.height};
    if (f->pose[0]) [_r->ink paint:f texture:_r->atlas command:cmd result:&result];
    double sx=w/f->w, sy=h/f->h;
    NSInteger x=MAX(0,ceil(f->clip[0]*sx-.01)), y=MAX(0,ceil(f->clip[1]*sy-.01));
    NSInteger x1=MIN(w,floor(f->clip[2]*sx+.01)), y1=MIN(h,floor(f->clip[3]*sy+.01));
    Uniforms u = {f->w,f->h,1./f->dpr,f->time,f->frost[0],f->frost[1],f->frost[2],f->frost[3],f->radius,0};
    Uniforms ice = u;
    ice.w = (x1-x)/f->dpr;
    ice.h = (y1-y)/f->dpr;
    if (f->battery) ice.time = -1;
    if (MAX(f->frost[0],f->frost[1])>.004 && x1>x && y1>y) {
        if (![self prepareIce:cmd uniforms:ice battery:f->battery]) { xq_metal_fail(); return; }
    } else _ice = nil;

    MTLRenderPassDescriptor *p = target(drawable.texture);
    p.depthAttachment.texture = _depth;
    p.depthAttachment.loadAction = MTLLoadActionClear;
    p.depthAttachment.clearDepth = 1;
    p.depthAttachment.storeAction = MTLStoreActionDontCare;
    id<MTLRenderCommandEncoder> e = [cmd renderCommandEncoderWithDescriptor:p];
    if (!e) { xq_metal_fail(); return; }
    if (x1>x && y1>y) {
        [e setScissorRect:(MTLScissorRect){x,y,x1-x,y1-y}];
        uniforms(e,u);
        // 深度遮挡、后景、积雪、角色、前景和加色光效的顺序与 renderer.js 相同。
        XQSlice draws[] = {f->occlusion,f->sprites[0],f->piles,f->sprites[1],f->sprites[2],f->sprites[3]};
        Pass passes[] = {Cover,Normal,Pile,Normal,Normal,Glow};
        [e setFragmentTexture:_r->atlas atIndex:0];
        for (int i=0;i<6;i++) {
            XQSlice data = draws[i];
            if (!data.len) continue;
            id<MTLBuffer> buf = [_r->device newBufferWithBytes:data.data length:data.len options:MTLResourceStorageModeShared];
            if (!buf) { [e endEncoding]; xq_metal_fail(); return; }
            [e setVertexBuffer:buf offset:0 atIndex:0];
            [e setRenderPipelineState:_r->pipeline[passes[i]]];
            [e setDepthStencilState:i==0 ? _r->writeDepth : _r->readDepth];
            if (passes[i]==Pile) {
                const size_t *ranges = f->ranges.data;
                for (size_t k=0;k<f->ranges.len/sizeof(size_t);k+=2) {
                    [e drawPrimitives:MTLPrimitiveTypeTriangleStrip vertexStart:ranges[k] vertexCount:ranges[k+1]];
                    result.draws++;
                }
                continue;
            }
            if (i==0) [e drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:data.len/12];
            else [e drawPrimitives:MTLPrimitiveTypeTriangleStrip vertexStart:0 vertexCount:4 instanceCount:data.len/64];
            result.draws++;
        }
        [e setDepthStencilState:_r->noDepth];
        if (_ice) {
            [e setViewport:(MTLViewport){x,y,x1-x,y1-y,0,1}];
            [e setRenderPipelineState:_r->pipeline[Frost]];
            [e setFragmentTexture:_ice atIndex:0];
            uniforms(e,ice);
            [e drawPrimitives:MTLPrimitiveTypeTriangleStrip vertexStart:0 vertexCount:4];
            result.draws++;
        }
        const double *d = f->dock;
        if (d[2]>d[0] && d[3]>d[1]) {
            double dx=floor(d[0]*sx), dy=floor(d[1]*sy);
            [e setViewport:(MTLViewport){dx,dy,ceil(d[2]*sx)-dx,ceil(d[3]*sy)-dy,0,1}];
            [e setRenderPipelineState:_r->pipeline[Dock]];
            u.w = d[2]-d[0]; u.h = d[3]-d[1];
            uniforms(e,u);
            [e drawPrimitives:MTLPrimitiveTypeTriangleStrip vertexStart:0 vertexCount:4];
            result.draws++;
        }
    }
    [e endEncoding];
    id<MTLBuffer> pixels = nil;
    size_t stride = (w*4+255)&~255UL;
    if (f->capture && !f->contact) {
        pixels = [_r->device newBufferWithLength:stride*h options:MTLResourceStorageModeShared];
        if (!pixels) { xq_metal_fail(); return; }
        id<MTLBlitCommandEncoder> blit = [cmd blitCommandEncoder];
        [blit copyFromTexture:drawable.texture sourceSlice:0 sourceLevel:0 sourceOrigin:MTLOriginMake(0,0,0)
           sourceSize:MTLSizeMake(w,h,1) toBuffer:pixels destinationOffset:0 destinationBytesPerRow:stride destinationBytesPerImage:stride*h];
        [blit endEncoding];
    }
    [cmd presentDrawable:drawable];
    __weak XQMetalView *owner = self;
    [cmd addCompletedHandler:^(id<MTLCommandBuffer> done) {
        if (done.status==MTLCommandBufferStatusError) dispatch_async(dispatch_get_main_queue(),^{
            if (xq_metal_current(owner)) xq_metal_fail();
        });
    }];
    [cmd commit];
    result.submitted = CACurrentMediaTime()*1000.;
    result.draw = result.submitted-start*1000.;
    result.wall = NSDate.date.timeIntervalSince1970*1000.;
    NSData *png = nil;
    if (pixels) {
        [cmd waitUntilCompleted];
        CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        CGContextRef ctx = CGBitmapContextCreate(pixels.contents,w,h,8,stride,space,kCGBitmapByteOrder32Little|kCGImageAlphaPremultipliedFirst);
        CGColorSpaceRelease(space);
        CGImageRef image = CGBitmapContextCreateImage(ctx);
        NSBitmapImageRep *rep = [[NSBitmapImageRep alloc] initWithCGImage:image];
        png = [rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
        CGImageRelease(image);
        CGContextRelease(ctx);
    } else if (f->contact) png = [_r->ink contact:f];
    uint64_t key = self.identifierNumber;
    void (^reply)(void) = ^{
        xq_metal_receipt(key,&result,(XQSlice){png.bytes,png.length});
        xq_metal_wake();
    };
    if (f->delay) dispatch_after(dispatch_time(DISPATCH_TIME_NOW,f->delay*NSEC_PER_MSEC),dispatch_get_main_queue(),reply);
    else reply();
}
@end
