#import <AppKit/AppKit.h>
#import <Metal/Metal.h>
#import <QuartzCore/QuartzCore.h>

typedef struct { const void *data; size_t len; } XQSlice;
enum { XQPoseLength = 38 };
typedef struct {
    uint64_t epoch,seq;
    double w,h,dpr,time,clip[4],dock[4],radius,frost[4];
    XQSlice occlusion,piles,ranges,sprites[4];
    double pose[XQPoseLength];
    XQSlice original,contactSheet;
    size_t contact;
    bool contactAppear;
    uint32_t delay,drawDelay;
    bool battery,capture;
} XQDraw;
typedef struct {
    uint64_t epoch,seq;
    double ink[4],submitted,wall,draw;
    size_t draws;
    uint32_t width,height;
} XQResult;
extern void xq_metal_receipt(uint64_t key,const XQResult *r,XQSlice png);
extern void xq_metal_fail(void);
extern void xq_metal_wake(void);
extern bool xq_stall_probe(void);
extern bool xq_trace_wait(void);

@interface XQMetalView : NSView
@property uint64_t identifierNumber,screenNumber;
- (instancetype)initWithFrame:(NSRect)frame shader:(XQSlice)shader atlas:(XQSlice)atlas;
- (void)submit:(const XQDraw *)frame;
@end

extern bool xq_metal_current(XQMetalView *view);

@interface XQInk : NSObject
- (void)paint:(const XQDraw *)frame texture:(id<MTLTexture>)atlas command:(id<MTLCommandBuffer>)cmd result:(XQResult *)out;
- (NSData *)contact:(const XQDraw *)frame;
@end
