// 控制器管理窗口编号、输入授权和应用状态。这里仅桥接必须在主线程调用的系统对象。
#import <AppKit/AppKit.h>
#import <IOKit/pwr_mgt/IOPMLib.h>
#import <time.h>
#import <stdio.h>
#import <string.h>
#import <stdatomic.h>
#import <dispatch/dispatch.h>
#import <CoreGraphics/CoreGraphics.h>
#import <QuartzCore/QuartzCore.h>
#import <ServiceManagement/ServiceManagement.h>
#import <WebKit/WebKit.h>
#import "metal.h"

typedef uint64_t ID;
typedef struct { double x, y, w, h; } XRect;
typedef struct { double x, y; } XPoint;
extern void xq_native(uint32_t type, ID identifier, double x, double y, const char *text);
extern uint8_t xq_bot_role(ID key);
enum { XQChat = 1, XQBubble = 2 };
enum { Web = 1, Lost, Command, Blur, Screen, Sleep, Wake, Down, Move, Up, Cancel, Pulse, Drop, Picked, Snapshot, Hover, Hide, Attachments };
// Command 的编号字段与 platform/mac.rs 对齐，只记录命令来源，不记录键值或其他窗口。
enum { FromTray = 1, FromTrayMenu, FromAppMenu, FromShortcut, FromTermination };
static double primaryHeight;
static BOOL lab, scripted, passive;
static ID hitToken, hitScreen, upProof;
static BOOL lastDisarmConfirmed;
static XRect hitRect;
static BOOL tracking;
static ID menuGeneration;
static NSPanel *hitPanel, *testPanel;
static BOOL choosing;
static NSOpenPanel *currentPicker;
static NSStatusItem *tray;
static NSMutableDictionary<NSNumber *, NSPanel *> *surfaces;
static NSMutableDictionary<NSNumber *, WKWebView *> *pages;
static NSMutableSet<NSNumber *> *dockWindows, *aboveDock;
static NSMutableArray *watchers;
static NSTimer *pulseTimer, *heartbeat;
static BOOL stallProbe, traceWait;
bool xq_stall_probe(void) { return stallProbe; }
bool xq_trace_wait(void) { return traceWait; }
static NSMenu *contextMenu;
static double lastPulse;
static BOOL inMenu, testingBinding, pendingMenu, pendingEnabled, pendingSnooze;
static NSInteger clicks;
static NSArray *lastScreenList;
static BOOL watchingHardware, scanningScreens, nestedLayout, completeScan;
static BOOL geometryTrusted, sessionLocked, sessionAway, pendingScanNotice;
// CG 可在任意线程先报告重配。只有主线程消费了最新代次并完整重读，旧授权才可再次开放。
static _Atomic(uint64_t) hardwareGeneration;
static uint64_t deliveredGeneration, publishedGeneration;
static BOOL trustedGeometry(void) {
    return geometryTrusted && !sessionLocked && !sessionAway &&
        publishedGeneration == atomic_load(&hardwareGeneration);
}
static unsigned showingWindow;
static NSArray *readScreens(double *height, BOOL verifyActive);
static void forgetPanelFocus(void);
static void reservePanelFocus(void);
static void deliverPanelFocus(void);
static void workspaceActivated(void);
// 只计数菜单已派发、控制器尚未处理的打开命令。失焦作废意图时不丢失排队标记。
static NSUInteger queuedPanelOpens;

static NSRect cocoa(XRect r) {
    return NSMakeRect(r.x, primaryHeight - r.y - r.h, r.w, r.h);
}
static XRect global(NSRect r) {
    return (XRect){r.origin.x, primaryHeight - NSMaxY(r), r.size.width, r.size.height};
}
static NSDictionary *rectangle(NSRect frame, double height) {
    return @{@"x":@(NSMinX(frame)), @"y":@(height - NSMaxY(frame)),
             @"w":@(NSWidth(frame)), @"h":@(NSHeight(frame))};
}
static char *encoded(id object) {
    NSData *data = [NSJSONSerialization dataWithJSONObject:object options:0 error:nil];
    if (!data) return NULL;
    char *result = malloc(data.length + 1);
    if (result) {
        memcpy(result, data.bytes, data.length);
        result[data.length] = 0;
    }
    return result;
}
static void pathsEvent(uint32_t type, ID ticket, NSArray<NSURL *> *urls, double x, double y) {
    NSMutableArray *paths = [NSMutableArray array];
    for (NSURL *url in urls) if (url.isFileURL && url.path.length) [paths addObject:url.path];
    char *json = encoded(paths);
    xq_native(type, ticket, x, y, json);
    free(json);
}

@interface XQPanel : NSPanel
@property BOOL acceptsKey;
@property ID botID;
@property BOOL bubble;
@property(strong) NSEvent *titlePress;
@end
@implementation XQPanel
- (BOOL)canBecomeKeyWindow { return self.acceptsKey; }
- (BOOL)canBecomeMainWindow { return NO; }
- (NSRect)constrainFrameRect:(NSRect)frame toScreen:(NSScreen *)screen { return frame; }
- (void)sendEvent:(NSEvent *)event {
    // 标题栏由 WebKit 命中，收到异步 move 消息时仍须使用本窗原始按下事件。
    if (self.botID && !self.bubble) {
        if (event.type == NSEventTypeLeftMouseDown) self.titlePress = event;
        if (event.type == NSEventTypeLeftMouseUp) self.titlePress = nil;
    }
    [super sendEvent:event];
}
- (BOOL)performKeyEquivalent:(NSEvent *)event {
    if (self.botID && self.keyWindow &&
        (event.modifierFlags & NSEventModifierFlagDeviceIndependentFlagsMask) == NSEventModifierFlagCommand) {
        NSString *key = event.charactersIgnoringModifiers.lowercaseString;
        if (!self.bubble && [key isEqualToString:@"m"]) {
            [self miniaturize:nil];
            return YES;
        }
        if ([key isEqualToString:@"w"]) {
            xq_native(Hide, self.botID, 0, 0, NULL);
            return YES;
        }
        SEL action = NULL;
        if ([key isEqualToString:@"a"]) action = @selector(selectAll:);
        if ([key isEqualToString:@"c"]) action = @selector(copy:);
        if ([key isEqualToString:@"v"]) action = @selector(paste:);
        if ([key isEqualToString:@"x"]) action = @selector(cut:);
        if (action && [NSApp sendAction:action to:nil from:self]) return YES;
    }
    return [super performKeyEquivalent:event];
}
@end

bool xq_chat_mini(ID key, bool minimize) {
    XQPanel *win = (XQPanel *)surfaces[@(key)];
    if (!win || win.botID != key || win.bubble) return false;
    if (minimize && win.visible && !win.attachedSheet) [win miniaturize:nil];
    return win.miniaturized;
}

void xq_move_chat(ID key) {
    XQPanel *win = (XQPanel *)surfaces[@(key)];
    NSEvent *press = win.titlePress;
    win.titlePress = nil;
    if (win.botID == key && !win.bubble && win.visible && press && press.window == win &&
        trustedGeometry() && !inMenu && (NSEvent.pressedMouseButtons & 1)) {
        [win performWindowDragWithEvent:press];
    }
}

static XQPanel *makePanel(XRect bounds, BOOL settings) {
    NSWindowStyleMask style = NSWindowStyleMaskBorderless;
    if (!settings) style |= NSWindowStyleMaskNonactivatingPanel;
    XQPanel *win = [[XQPanel alloc] initWithContentRect:cocoa(bounds) styleMask:style backing:NSBackingStoreBuffered defer:NO];
    win.releasedWhenClosed = NO;
    win.acceptsKey = settings;
    win.opaque = NO;
    win.backgroundColor = NSColor.clearColor;
    win.hasShadow = settings;
    win.ignoresMouseEvents = !settings;
    win.hidesOnDeactivate = NO;
    win.movable = NO;
    win.animationBehavior = NSWindowAnimationBehaviorNone;
    win.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces | NSWindowCollectionBehaviorFullScreenAuxiliary |
        NSWindowCollectionBehaviorStationary | NSWindowCollectionBehaviorIgnoresCycle;
    win.level = settings ? NSPopUpMenuWindowLevel : NSScreenSaverWindowLevel;
    [win setFrame:cocoa(bounds) display:NO];
    return win;
}

// 巡检、按下与拖动可能早于完整枚举。任何调用点都不能给 NSNull 或错误类型发送数值消息。
static CGDirectDisplayID screenIdentifier(NSScreen *screen) {
    NSNumber *number = screen.deviceDescription[@"NSScreenNumber"];
    if (![number isKindOfClass:NSNumber.class] || CFGetTypeID((__bridge CFTypeRef)number) == CFBooleanGetTypeID() ||
        !number.unsignedIntValue || number.doubleValue != number.unsignedIntValue) return 0;
    return number.unsignedIntValue;
}
static BOOL inactivePanel(NSPanel *win) {
    return [win isKindOfClass:XQPanel.class] && (win.styleMask & NSWindowStyleMaskNonactivatingPanel) &&
        !win.canBecomeKeyWindow && !win.canBecomeMainWindow;
}
int xq_health(ID token, XRect bounds) {
    if (inMenu || !trustedGeometry()) return 0;
    if (token && token == upProof) return 1;
    if (!token || token != hitToken || !hitPanel || !hitPanel.visible || hitPanel.keyWindow ||
        hitPanel.mainWindow || hitPanel.ignoresMouseEvents || hitPanel.level != NSScreenSaverWindowLevel + 1 ||
        !NSEqualRects(hitPanel.frame, cocoa(bounds))) return 0;
    if (!hitPanel.onActiveSpace || !inactivePanel(hitPanel)) return 2;
    return hitScreen && screenIdentifier(hitPanel.screen) == hitScreen ? 1 : 0;
}
void xq_disarm(bool retire) {
    const BOOL wasArmed = hitToken && hitPanel.visible;
    const NSInteger number = wasArmed ? hitPanel.windowNumber : 0;
    const NSRect frame = hitPanel.frame;
    hitPanel.ignoresMouseEvents = YES;
    hitPanel.alphaValue = 0;
    tracking = NO;
    hitToken = hitScreen = 0;
    upProof = 0;
    lastDisarmConfirmed = YES;
    [hitPanel orderOut:nil];
    if (wasArmed) {
        [CATransaction flush];
        // WindowServer 用自己的提交周期。只等原生命中编号撤销，绝不把释放推到下一帧。
        NSPoint center = NSMakePoint(NSMidX(frame), NSMidY(frame));
        double deadline = CACurrentMediaTime()+.040;
        struct timespec pause = {0, 180000};
        while ([NSWindow windowNumberAtPoint:center belowWindowWithWindowNumber:0] == number) {
            if (CACurrentMediaTime() >= deadline) {
                // 仍能命中旧窗时退役该对象，不能把超时解释成一次成功投放。
                lastDisarmConfirmed = NO;
                retire = true;
                break;
            }
            nanosleep(&pause, NULL);
        }
    }
    if (retire) {
        [hitPanel close];
        hitPanel = nil;
    }
}
static void invalidate(void) {
    ID token = hitToken;
    if (token || upProof) xq_disarm(false);
    if (token) xq_native(Cancel, token, 0, 0, NULL);
}
static void mouse(uint32_t kind, NSEvent *event) {
    ID token = hitToken;
    if (!token) return;
    if (!trustedGeometry()) { invalidate(); return; }
    NSPoint p = [hitPanel convertPointToScreen:event.locationInWindow];
    if (kind == Down) {
        if (xq_health(token, hitRect) != 1 || !NSPointInRect(p,hitPanel.frame) ||
            [NSWindow windowNumberAtPoint:p belowWindowWithWindowNumber:0] != hitPanel.windowNumber) {
            invalidate();
            return;
        }
        tracking = YES;
        lastPulse = CACurrentMediaTime();
        if (!scripted) [NSCursor.closedHandCursor set];
    } else if (kind == Up) {
        // 在 mouseUp: 返回前先恢复鼠标穿透，再将核验凭据交给控制器。
        BOOL valid = tracking && xq_health(token, hitRect) == 1;
        xq_disarm(false);
        if (valid && lastDisarmConfirmed && trustedGeometry()) upProof = token;
        else kind = Cancel;
    } else if (!tracking) return;
    else if (xq_health(token,hitRect) != 1) { invalidate(); return; }
    xq_native(kind, token, p.x, primaryHeight - p.y, NULL);
}
@interface XQHit : NSView
@end
@implementation XQHit
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
- (BOOL)acceptsFirstResponder { return NO; }
- (void)resetCursorRects { [self addCursorRect:self.bounds cursor:tracking ? NSCursor.closedHandCursor : NSCursor.openHandCursor]; }
- (void)cursorUpdate:(NSEvent *)event { [(tracking ? NSCursor.closedHandCursor : NSCursor.openHandCursor) set]; }
- (void)mouseDown:(NSEvent *)event { mouse(Down, event); }
- (void)mouseDragged:(NSEvent *)event { mouse(Move, event); }
- (void)mouseUp:(NSEvent *)event { mouse(Up, event); }
- (void)cancelOperation:(id)sender { invalidate(); }
- (void)rightMouseDown:(NSEvent *)event { invalidate(); }
@end

static void prepareHit(void) {
    if (hitPanel) return;
    hitPanel = makePanel((XRect){0,0,8,8}, NO);
    hitPanel.level = NSScreenSaverWindowLevel + 1;
    hitPanel.backgroundColor = [NSColor colorWithWhite:1 alpha:0.012];
    hitPanel.contentView = [[XQHit alloc] initWithFrame:NSMakeRect(0,0,8,8)];
    hitPanel.acceptsMouseMovedEvents = YES;
}
int xq_arm(ID token, ID screen, XRect bounds) {
    if (!trustedGeometry() || choosing || inMenu || passive || !token || tracking) return 0;
    const ID generation = menuGeneration;
    prepareHit();
    if (!inactivePanel(hitPanel)) { xq_disarm(true); return 2; }
    const BOOL opening = token != hitToken || !hitPanel.visible;
    if (opening) {
        NSDictionary *session = CFBridgingRelease(CGSessionCopyCurrentDictionary());
        if (!session || [session[@"CGSSessionScreenIsLocked"] boolValue] ||
            ![session[(__bridge NSString *)kCGSessionOnConsoleKey] boolValue]) return 2;
    }
    hitPanel.ignoresMouseEvents = YES;
    [hitPanel setFrame:cocoa(bounds) display:NO];
    hitPanel.alphaValue = 1;
    [hitPanel orderFrontRegardless];
    hitToken = token;
    hitScreen = screen;
    upProof = 0;
    hitRect = bounds;
    if (generation != menuGeneration || inMenu || !trustedGeometry() || hitPanel.keyWindow ||
        !NSEqualRects(hitPanel.frame, cocoa(bounds)) || !hitPanel.onActiveSpace ||
        !hitScreen || screenIdentifier(hitPanel.screen) != hitScreen) {
        int result = hitPanel.onActiveSpace ? 0 : 2;
        xq_disarm(result == 2);
        return result;
    }
    hitPanel.ignoresMouseEvents = NO;
    [hitPanel displayIfNeeded];
    [CATransaction flush];
    if (generation != menuGeneration || inMenu || hitToken != token) {
        xq_disarm(false);
        return 0;
    }
    [hitPanel invalidateCursorRectsForView:hitPanel.contentView];
    if (!scripted) [NSCursor.openHandCursor set];
    // 仅新授权等待 WindowServer 接纳本窗，防止第一次按下落在上一个窗口。
    // 普通逐帧跟随不等待。按下还会独立核对真实点击位置和窗口编号。
    if (opening) {
        NSRect r = hitPanel.frame;
        NSPoint center = NSMakePoint(NSMidX(r), NSMidY(r));
        NSInteger n = hitPanel.windowNumber;
        const double deadline = CACurrentMediaTime() + .040;
        struct timespec pause = {0, 180000};
        while ([NSWindow windowNumberAtPoint:center belowWindowWithWindowNumber:0] != n) {
            if (generation != menuGeneration || inMenu || !trustedGeometry() || CACurrentMediaTime() >= deadline) {
                xq_disarm(false);
                return 0;
            }
            nanosleep(&pause, NULL);
        }
    }
    int result = xq_health(token, bounds);
    if (result != 1) xq_disarm(result == 2);
    return result;
}

@interface XQView : WKWebView
@property ID identifierNumber;
@property ID screenNumber;
@property BOOL localDocument;
@end
@implementation XQView
- (NSMenu *)menuForEvent:(NSEvent *)event { return nil; }
- (BOOL)acceptsFirstMouse:(NSEvent *)event {
    return xq_bot_role(self.identifierNumber) != 0 || [super acceptsFirstMouse:event];
}
@end

// 保留 WebKit 的原生点击、滚动和可访问性。只让最外层材质视图注册目录拖放。
// WKWebView 会异步替换内容子视图，进入文件夹页与常规巡检均复核注册链。
extern ID xq_drop_ticket(double x, double y);
static id fixtureDrag;
static void removeWebDestinations(NSView *view) {
    if (view.registeredDraggedTypes.count) [view unregisterDraggedTypes];
    for (NSView *child in view.subviews) removeWebDestinations(child);
}
@interface XQMaterial : NSVisualEffectView
@end
@implementation XQMaterial
- (ID)ticket:(id<NSDraggingInfo>)sender point:(XPoint *)out {
    XQView *page = (XQView *)pages[@0];
    if ((lab && (!scripted || sender != fixtureDrag)) || !trustedGeometry() || choosing ||
        !page.localDocument || page.superview != self || !self.window.visible || !self.window.onActiveSpace ||
        self.window != surfaces[@0] || sender.draggingDestinationWindow != self.window ||
        !(sender.draggingSourceOperationMask & NSDragOperationCopy)) return 0;
    NSPoint p = [page convertPoint:sender.draggingLocation fromView:nil];
    *out = (XPoint){p.x, page.flipped ? p.y : NSHeight(page.bounds) - p.y};
    return xq_drop_ticket(out->x,out->y);
}
- (NSDragOperation)draggingEntered:(id<NSDraggingInfo>)sender {
    if (lab && (!scripted || sender != fixtureDrag)) return NSDragOperationNone;
    if (![sender.draggingPasteboard canReadObjectForClasses:@[NSURL.class] options:@{NSPasteboardURLReadingFileURLsOnlyKey:@YES}]) return NSDragOperationNone;
    return [self draggingUpdated:sender];
}
- (NSDragOperation)draggingUpdated:(id<NSDraggingInfo>)sender {
    XPoint p;
    if (![self ticket:sender point:&p]) {
        xq_native(Hover,0,-1,-1,NULL);
        return NSDragOperationNone;
    }
    xq_native(Hover,0,p.x,p.y,NULL);
    return NSDragOperationCopy;
}
- (void)draggingExited:(id<NSDraggingInfo>)sender { xq_native(Hover,0,-1,-1,NULL); }
- (BOOL)prepareForDragOperation:(id<NSDraggingInfo>)sender {
    XPoint p;
    return [self ticket:sender point:&p] != 0;
}
- (BOOL)performDragOperation:(id<NSDraggingInfo>)sender {
    XPoint p;
    ID ticket = [self ticket:sender point:&p];
    if (!ticket) return NO;
    NSArray *urls = [sender.draggingPasteboard readObjectsForClasses:@[NSURL.class] options:@{NSPasteboardURLReadingFileURLsOnlyKey:@YES}];
    [self draggingExited:sender];
    if (!urls.count || ticket != [self ticket:sender point:&p]) return NO;
    pathsEvent(Drop,ticket,urls,p.x,p.y);
    return YES;
}
@end
void xq_refresh_drop(void) {
    XQView *page = (XQView *)pages[@0];
    if (!page || ![page.superview isKindOfClass:XQMaterial.class]) return;
    removeWebDestinations(page);
    if ((!lab || scripted) && ![page.superview.registeredDraggedTypes containsObject:NSPasteboardTypeFileURL])
        [page.superview registerForDraggedTypes:@[NSPasteboardTypeFileURL]];
}

// 隔离脚本只替代拖放源。命中测试、父链、注册类型、实际目的端和目录授权均复用生产路径。
// 不读写通用剪贴板，不向系统发送鼠标或 Finder 事件。
@interface XQFixtureDrag : NSObject
@property NSPoint draggingLocation;
@property (weak) NSWindow *draggingDestinationWindow;
@property (copy) NSArray<NSURL *> *urls;
@end
@implementation XQFixtureDrag
- (NSDragOperation)draggingSourceOperationMask { return NSDragOperationCopy; }
- (id)draggingPasteboard { return self; }
- (BOOL)canReadObjectForClasses:(NSArray *)classes options:(NSDictionary *)options {
    return [classes containsObject:NSURL.class] && [options[NSPasteboardURLReadingFileURLsOnlyKey] boolValue] && self.urls.count;
}
- (NSArray *)readObjectsForClasses:(NSArray *)classes options:(NSDictionary *)options {
    return [self canReadObjectForClasses:classes options:options] ? self.urls : @[];
}
@end
int xq_probe_drop(const uint8_t *data, size_t len, XPoint point) {
    if (!lab || !scripted || fixtureDrag || !data || !len) return -1;
    XQView *page = (XQView *)pages[@0];
    XQMaterial *host = (XQMaterial *)page.superview;
    if (![host isKindOfClass:XQMaterial.class] || !page.window.visible) return -2;
    NSPoint target = [page convertPoint:NSMakePoint(point.x,page.flipped ? point.y : NSHeight(page.bounds)-point.y) toView:nil];
    NSPoint local = host.superview ? [host.superview convertPoint:target fromView:nil] : target;
    NSView *current = [host hitTest:local];
    if (!current) return 0;
    while (current && ![current.registeredDraggedTypes containsObject:NSPasteboardTypeFileURL]) current = current.superview;
    if (current != host) return -3;
    NSArray *paths = [NSJSONSerialization JSONObjectWithData:[NSData dataWithBytes:data length:len] options:0 error:nil];
    NSMutableArray *urls = [NSMutableArray array];
    for (NSString *path in paths) [urls addObject:[NSURL fileURLWithPath:path isDirectory:YES]];
    XQFixtureDrag *fixture = [XQFixtureDrag new];
    fixture.draggingDestinationWindow = page.window;
    fixture.draggingLocation = target;
    fixture.urls = urls;
    fixtureDrag = fixture;
    id<NSDraggingInfo> sender = (id<NSDraggingInfo>)fixture;
    BOOL accepted = [host draggingEntered:sender] == NSDragOperationCopy &&
        [host prepareForDragOperation:sender] && [host performDragOperation:sender];
    fixtureDrag = nil;
    return accepted ? 1 : 0;
}

// 同步跟踪菜单时，sendEvent 仍占着外层泵。只有这段时间额外安排一次到期唤醒。
// 计时器不持有回调上下文。退出事件循环后，即使计时器再次触发也不能使用旧指针。
typedef double (*XQTick)(const void *);
static XQTick menuTick;
static const void *tickContext;
static NSTimer *menuTimer;
static NSMenu *trackingRoot;
static NSUInteger menuDepth;
static BOOL ticking, finishPump;
static BOOL probeRequested, probing;
static unsigned trackingTicks, otherTicks;
ID xq_menu_generation(void) { return menuGeneration; }
static void stopMenuTimer(void) {
    [menuTimer invalidate];
    menuTimer = nil;
}
static void scheduleMenuTick(double delay) {
    if (!inMenu || ticking || !menuTick || finishPump || menuTimer) return;
    menuTimer = [NSTimer timerWithTimeInterval:MAX(.0005,delay) repeats:NO block:^(NSTimer *timer) {
        if (timer != menuTimer || !inMenu || !menuTick || finishPump) return;
        menuTimer = nil;
        ticking = YES;
        if (probing) {
            if ([NSRunLoop.mainRunLoop.currentMode isEqualToString:NSEventTrackingRunLoopMode]) trackingTicks++;
            else otherTicks++;
        }
        double next;
        @autoreleasepool { next = menuTick(tickContext); }
        ticking = NO;
        if (next < 0.) {
            finishPump = YES;
            [trackingRoot cancelTracking];
        } else scheduleMenuTick(next);
    }];
    [NSRunLoop.mainRunLoop addTimer:menuTimer forMode:NSEventTrackingRunLoopMode];
    [NSRunLoop.mainRunLoop addTimer:menuTimer forMode:NSDefaultRunLoopMode];
}
static void beginTracking(NSMenu *root) {
    if (menuDepth++ != 0) return;
    trackingRoot = root;
    inMenu = YES;
    menuGeneration++;
    invalidate();
    scheduleMenuTick(0.);
}
static void endTracking(void) {
    if (!menuDepth || --menuDepth) return;
    stopMenuTimer();
    trackingRoot = nil;
    inMenu = NO;
    menuGeneration++;
}
// AppKit 在应用菜单栏的根菜单发开始和结束通知。托盘弹出菜单另用成对的作用域，
// 不依赖子菜单是否重复发通知，也不观察其他应用的输入。
static void watchMenu(NSMenu *bar) {
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    for (NSString *name in @[NSMenuDidBeginTrackingNotification, NSMenuDidEndTrackingNotification]) {
        id observer = [center addObserverForName:name object:bar queue:nil usingBlock:^(NSNotification *n) {
            if ([n.name isEqualToString:NSMenuDidBeginTrackingNotification]) beginTracking(n.object);
            else endTracking();
        }];
        [watchers addObject:@[center,observer]];
    }
}

@interface XQBridge : NSObject <NSApplicationDelegate, NSWindowDelegate, WKScriptMessageHandler, WKNavigationDelegate>
@end
static XQBridge *bridge;
@implementation XQBridge
- (void)userContentController:(WKUserContentController *)controller didReceiveScriptMessage:(WKScriptMessage *)m {
    XQView *page = (XQView *)m.webView;
    // 只接受当前页面首次离线文档的顶层消息。失去进程、重建或子框架均无法沿用原桥。
    if (!m.frameInfo.mainFrame || !page.localDocument || pages[@(page.identifierNumber)] != page ||
        ![m.name isEqualToString:@"xueqi"] || controller != page.configuration.userContentController ||
        ![m.frameInfo.request.URL.absoluteString isEqualToString:@"about:blank"] ||
        ![m.body isKindOfClass:NSString.class]) return;
    xq_native(Web, page.identifierNumber, 0, 0, [m.body UTF8String]);
}
- (void)webView:(WKWebView *)view decidePolicyForNavigationAction:(WKNavigationAction *)action decisionHandler:(void (^)(WKNavigationActionPolicy))decide {
    XQView *page = (XQView *)view;
    BOOL allowed = pages[@(page.identifierNumber)] == page && !page.localDocument &&
        action.targetFrame.mainFrame && [action.request.URL.absoluteString isEqualToString:@"about:blank"] &&
        action.navigationType == WKNavigationTypeOther;
    if (allowed) page.localDocument = YES;
    decide(allowed ? WKNavigationActionPolicyAllow : WKNavigationActionPolicyCancel);
}
- (void)webViewWebContentProcessDidTerminate:(WKWebView *)view {
    XQView *page = (XQView *)view;
    if (pages[@(page.identifierNumber)] != view) return;
    if (!page.identifierNumber) forgetPanelFocus();
    page.localDocument = NO;
    // 另一块屏的渲染进程掉线，不应取消当前屏已经接手的拖拽。
    if (page.screenNumber && page.screenNumber == hitScreen) invalidate();
    xq_native(Lost, page.identifierNumber, 0, 0, NULL);
}
- (BOOL)windowShouldClose:(NSWindow *)sender {
    if ([sender isKindOfClass:XQPanel.class] && ((XQPanel *)sender).botID) {
        xq_native(Hide, ((XQPanel *)sender).botID, 0, 0, NULL);
        return NO;
    }
    return YES;
}
- (void)windowDidDeminiaturize:(NSNotification *)n {
    XQPanel *win = n.object;
    if (!win.botID || win.bubble || win != surfaces[@(win.botID)] || !win.visible || inMenu) return;
    // 最小化与还原是异步的，动画结束前的 makeKey 请求可能被系统忽略。
    [NSApp activateIgnoringOtherApps:YES];
    [win makeKeyAndOrderFront:nil];
    [win makeFirstResponder:pages[@(win.botID)]];
}
- (void)windowDidResignKey:(NSNotification *)n {
    if (n.object == surfaces[@0]) forgetPanelFocus();
    if (n.object == surfaces[@0] && !choosing) {
        invalidate();
        xq_native(Blur, 0, 0, 0, NULL);
    }
}
- (void)applicationDidResignActive:(NSNotification *)n { forgetPanelFocus(); invalidate(); }
- (NSApplicationTerminateReply)applicationShouldTerminate:(NSApplication *)sender {
    forgetPanelFocus();
    invalidate();
    xq_native(Command, FromTermination, 0, 0, "quit");
    return NSTerminateCancel;
}
- (void)menuItem:(NSMenuItem *)item {
    invalidate();
    NSMenu *root = item.menu;
    while (root.supermenu) root = root.supermenu;
    ID source = root == contextMenu ? FromTrayMenu : FromAppMenu;
    if (item.keyEquivalent.length && (testingBinding || NSApp.currentEvent.type == NSEventTypeKeyDown))
        source = FromShortcut;
    if (inMenu && !lab && [item.representedObject isEqual:@"show"]) {
        queuedPanelOpens++;
        reservePanelFocus();
    }
    xq_native(Command, source, 0, 0, [item.representedObject UTF8String]);
}
- (void)status:(NSStatusBarButton *)sender {
    if (inMenu) return;
    invalidate();
    if (!testingBinding && (NSApp.currentEvent.type == NSEventTypeRightMouseUp ||
        (NSApp.currentEvent.modifierFlags & NSEventModifierFlagControl))) {
        beginTracking(contextMenu);
        @try {
            [NSMenu popUpContextMenu:contextMenu withEvent:NSApp.currentEvent forView:sender];
        } @finally {
            endTracking();
        }
    } else xq_native(Command,FromTray,0,0,"toggle");
}
@end

static NSMenuItem *menuAction(NSMenu *menu, NSString *label, NSString *command, NSString *shortcut) {
    NSMenuItem *item = [menu addItemWithTitle:label action:@selector(menuItem:) keyEquivalent:shortcut];
    item.target = bridge;
    item.representedObject = command;
    return item;
}
void xq_menu(bool enabled, bool snoozed) {
    if (inMenu) {
        pendingMenu = YES;
        pendingEnabled = enabled;
        pendingSnooze = snoozed;
        return;
    }
    pendingMenu = NO;
    contextMenu = [[NSMenu alloc] initWithTitle:@"雪栖"];
    menuAction(contextMenu, @"打开雪栖…", @"show", @"");
    [contextMenu addItem:NSMenuItem.separatorItem];
    menuAction(contextMenu, @"来场暴风雪", @"bury", @"");
    menuAction(contextMenu, @"派出铲雪车", @"plow", @"");
    menuAction(contextMenu, @"清空积雪", @"clear", @"");
    [contextMenu addItem:NSMenuItem.separatorItem];
    if (snoozed) menuAction(contextMenu, @"立即恢复降雪", @"wake", @"");
    else {
        NSMenuItem *item = [contextMenu addItemWithTitle:@"暂停降雪" action:nil keyEquivalent:@""];
        NSMenu *pause = [[NSMenu alloc] initWithTitle:item.title];
        menuAction(pause, @"15 分钟", @"15", @"");
        menuAction(pause, @"1 小时", @"60", @"");
        menuAction(pause, @"到明早 8 点", @"tomorrow", @"");
        item.submenu = pause;
    }
    menuAction(contextMenu, @"开启降雪", @"enabled", @"").state = enabled ? NSControlStateValueOn : NSControlStateValueOff;
    [contextMenu addItem:NSMenuItem.separatorItem];
    menuAction(contextMenu, @"检查更新…", @"update-check", @"");
    menuAction(contextMenu, @"退出雪栖", @"quit", @"");
}
// 验收仅允许当前进程的菜单项，不弹出系统菜单、不投递全局输入。实际 action 仍由 AppKit 路由。
static NSMenuItem *boundItem(NSMenu *menu, NSString *command) {
    for (NSMenuItem *item in menu.itemArray) {
        if ([item.representedObject isEqualToString:command]) return item;
        if (item.submenu) {
            NSMenuItem *match = boundItem(item.submenu, command);
            if (match) return match;
        }
    }
    return nil;
}
int xq_binding(int origin, const char *command) {
    if (!scripted || passive || !command || inMenu || testingBinding) return 0;
    NSString *name=[NSString stringWithUTF8String:command];
    if (origin == FromTray) {
        if (![name isEqualToString:@"toggle"] || !tray.button.enabled) return 0;
        testingBinding=YES;
        BOOL sent=[NSApp sendAction:tray.button.action to:tray.button.target from:tray.button];
        testingBinding=NO;
        return sent ? 1 : 0;
    }
    if (origin != FromTrayMenu && origin != FromAppMenu && origin != FromShortcut) return 0;
    NSMenu *menu=origin==FromTrayMenu ? contextMenu : NSApp.mainMenu;
    NSMenuItem *item=boundItem(menu,name);
    if (!item || !item.enabled || item.target!=bridge || item.action!=@selector(menuItem:)) return 0;
    NSInteger index=[item.menu indexOfItem:item];
    if (index<0) return 0;
    BOOL checked=item.state==NSControlStateValueOn;
    if (origin == FromShortcut) {
        if (!item.keyEquivalent.length || item.keyEquivalentModifierMask!=NSEventModifierFlagCommand) return 0;
        BOOL hide=[name isEqualToString:@"hide"];
        if ((!hide && ![name isEqualToString:@"quit"]) ||
            ![item.keyEquivalent isEqualToString:hide ? @"h" : @"q"]) return 0;
        NSEvent *event=[NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint
            modifierFlags:NSEventModifierFlagCommand timestamp:NSProcessInfo.processInfo.systemUptime
            windowNumber:0 context:nil characters:item.keyEquivalent charactersIgnoringModifiers:item.keyEquivalent
            isARepeat:NO keyCode:hide ? 4 : 12];
        testingBinding=YES;
        BOOL sent=[menu performKeyEquivalent:event];
        testingBinding=NO;
        return sent ? 1 : 0;
    }
    [item.menu performActionForItemAtIndex:index];
    return checked ? 2 : 1;
}
// 屏幕参数提示不等于用户换屏。只有硬件刷新监听可用、全量屏幕几何不变、局部窗仍有效，
// 才交给控制器复核当前画布。空间、硬件、未知原因必须先撤原生授权，包括切出后再切回同一几何。
static void screenNotice(const char *reason, BOOL injected, NSArray *prior) {
    BOOL layout = strcmp(reason, "layout") == 0;
    if (scanningScreens) {
        forgetPanelFocus();
        nestedLayout = YES;
        geometryTrusted = NO;
        invalidate();
        if (!layout) xq_native(Screen, 8 | (watchingHardware?16:0), 0, 0, reason);
        return;
    }
    BOOL same = NO;
    if (layout && watchingHardware && prior.count && !showingWindow && trustedGeometry()) {
        double height;
        NSArray *now = readScreens(&height, NO);
        same = completeScan && !nestedLayout && height == primaryHeight && [prior isEqualToArray:now] &&
               (!hitToken || xq_health(hitToken, hitRect) == 1) && trustedGeometry();
    }
    ID flags = (same ? 1 : 0) | (injected ? 2 : 0) | (showingWindow ? 4 : 0) |
               (nestedLayout ? 8 : 0) | (watchingHardware ? 16 : 0);
    nestedLayout = NO;
    if (!same) {
        forgetPanelFocus();
        geometryTrusted = NO;
        invalidate();
    }
    xq_native(Screen, flags, 0, 0, reason);
}
static void hardwareChanged(CGDirectDisplayID display, CGDisplayChangeSummaryFlags flags, void *ctx) {
    (void)display;
    (void)flags;
    (void)ctx;
    // 窗口操作和显示器枚举都须转回主线程，不能在 CG 回调线程执行。
    uint64_t generation = atomic_fetch_add(&hardwareGeneration, 1) + 1;
    dispatch_async(dispatch_get_main_queue(), ^{
        if (watchingHardware && generation > deliveredGeneration) {
            deliveredGeneration = generation;
            screenNotice("hardware", NO, nil);
        }
    });
}
static void watch(NSNotificationCenter *center, NSString *name, uint32_t type, const char *reason) {
    id watcher = [center addObserverForName:name object:nil queue:NSOperationQueue.mainQueue usingBlock:^(NSNotification *n) {
        if (type == Screen) {
            screenNotice(reason, scripted && [n.userInfo[@"xqIsolated"] boolValue], lastScreenList);
            return;
        }
        if (strcmp(reason,"lock")==0) sessionLocked = type == Sleep;
        if (strcmp(reason,"session")==0) sessionAway = type == Sleep;
        if (type == Sleep) { forgetPanelFocus(); geometryTrusted = NO; }
        invalidate();
        xq_native(type, 0, 0, 0, reason);
    }];
    [watchers addObject:@[center, watcher]];
}
void xq_scope(void *data, void (*invoke)(void *)) {
    @autoreleasepool { invoke(data); }
}
void xq_check_session(void) {
    // 分布式解锁通知可能丢失。复用现有的每秒巡检，不主动唤醒显示器或切换会话。
    NSDictionary *session = CFBridgingRelease(CGSessionCopyCurrentDictionary());
    if (!session) return;
    BOOL locked=[session[@"CGSSessionScreenIsLocked"] boolValue];
    NSNumber *console = session[(__bridge NSString *)kCGSessionOnConsoleKey];
    BOOL away=console && !console.boolValue;
    if (sessionLocked!=locked) {
        forgetPanelFocus();
        sessionLocked=locked;
        geometryTrusted=NO;
        invalidate();
        xq_native(locked?Sleep:Wake,0,0,0,"lock");
    }
    if (console && sessionAway!=away) {
        forgetPanelFocus();
        sessionAway=away;
        geometryTrusted=NO;
        invalidate();
        xq_native(away?Sleep:Wake,0,0,0,"session");
    }
}
bool xq_start(bool isolated, bool synthetic, const uint8_t *icon, size_t length) {
    lab = isolated;
    scripted = isolated && synthetic;
    passive = NO;
    [NSApplication sharedApplication];
    [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
    bridge = [XQBridge new];
    NSApp.delegate = bridge;
    surfaces = [NSMutableDictionary dictionary];
    pages = [NSMutableDictionary dictionary];
    watchers = [NSMutableArray array];
    [NSApp finishLaunching];
    geometryTrusted = NO;
    sessionLocked = sessionAway = pendingScanNotice = NO;
    deliveredGeneration = publishedGeneration = atomic_load(&hardwareGeneration);
    NSMenu *bar = [NSMenu new];
    NSMenuItem *root = [bar addItemWithTitle:@"雪栖" action:nil keyEquivalent:@""];
    NSMenu *appMenu = [[NSMenu alloc] initWithTitle:@"雪栖"];
    menuAction(appMenu, @"打开雪栖…", @"show", @"");
    menuAction(appMenu, @"隐藏面板", @"hide", @"h");
    [appMenu addItem:NSMenuItem.separatorItem];
    menuAction(appMenu, @"退出雪栖", @"quit", @"q");
    root.submenu = appMenu;
    NSApp.mainMenu = bar;
    watchMenu(bar);
    tray = [NSStatusBar.systemStatusBar statusItemWithLength:NSSquareStatusItemLength];
    NSImage *picture = [[NSImage alloc] initWithData:[NSData dataWithBytes:icon length:length]];
    picture.template = YES;
    picture.size = NSMakeSize(18, 18);
    tray.button.image = picture;
    tray.button.toolTip = lab ? @"雪栖 · 隔离验证" : @"雪栖";
    tray.button.target = bridge;
    tray.button.action = @selector(status:);
    [tray.button sendActionOn:NSEventMaskLeftMouseUp|NSEventMaskRightMouseUp];
    lastScreenList = nil;
    watchingHardware = CGDisplayRegisterReconfigurationCallback(hardwareChanged, NULL) == kCGErrorSuccess;
    watch(NSNotificationCenter.defaultCenter, NSApplicationDidChangeScreenParametersNotification, Screen, "layout");
    NSNotificationCenter *workspace = NSWorkspace.sharedWorkspace.notificationCenter;
    // 菜单栏程序本身未必已激活。只观察切换信号，不读取或保存其他应用的身份。
    if (!lab) {
        id observer = [workspace addObserverForName:NSWorkspaceDidActivateApplicationNotification
            object:nil queue:NSOperationQueue.mainQueue usingBlock:^(NSNotification *n) {
                (void)n;
                workspaceActivated();
            }];
        [watchers addObject:@[workspace,observer]];
    }
    watch(workspace, NSWorkspaceActiveSpaceDidChangeNotification, Screen, "space");
    watch(workspace, NSWorkspaceWillSleepNotification, Sleep, "suspend");
    watch(workspace, NSWorkspaceDidWakeNotification, Wake, "suspend");
    watch(workspace, NSWorkspaceSessionDidResignActiveNotification, Sleep, "session");
    watch(workspace, NSWorkspaceSessionDidBecomeActiveNotification, Wake, "session");
    watch(workspace, NSWorkspaceScreensDidSleepNotification, Sleep, "displays");
    watch(workspace, NSWorkspaceScreensDidWakeNotification, Wake, "displays");
    watch(NSDistributedNotificationCenter.defaultCenter, @"com.apple.screenIsLocked", Sleep, "lock");
    watch(NSDistributedNotificationCenter.defaultCenter, @"com.apple.screenIsUnlocked", Wake, "lock");
    xq_check_session();
    prepareHit();
    pulseTimer = [NSTimer timerWithTimeInterval:0.050 repeats:YES block:^(NSTimer *timer) {
        (void)timer;
        if (!hitToken || !hitPanel.visible) return;
        double now = CACurrentMediaTime();
        if (!trustedGeometry() || (tracking && !scripted && !(NSEvent.pressedMouseButtons & 1) && now - lastPulse > .16)) {
            invalidate();
        } else {
            if (!tracking || (NSEvent.pressedMouseButtons & 1)) lastPulse = now;
            xq_native(Pulse, hitToken, 0, 0, NULL);
        }
    }];
    [NSRunLoop.mainRunLoop addTimer:pulseTimer forMode:NSRunLoopCommonModes];
    stallProbe = scripted && getenv("XQ_STALL_PROBE");
    traceWait = stallProbe || (scripted && getenv("XQ_HEARTBEAT"));
    if (traceWait) {
        __block double previous = CACurrentMediaTime();
        heartbeat = [NSTimer timerWithTimeInterval:.010 repeats:YES block:^(NSTimer *timer) {
            (void)timer;
            double now = CACurrentMediaTime();
            fprintf(stderr,"XQ_BEAT %.6f %.3f\n",now,(now-previous)*1000.);
            previous = now;
        }];
        [NSRunLoop.mainRunLoop addTimer:heartbeat forMode:NSRunLoopCommonModes];
    }
    return tray.button != nil;
}
// 仅性能对照。禁用设置面板和托盘的真实输入，两边窗口在同样的极低透明度下持续提交。
void xq_passive(void) {
    if (!scripted || surfaces.count) return;
    passive = YES;
    tray.button.enabled = NO;
}
// 仅供固定桌面的被动隔离试验。跟踪请求先入队，等当前一轮事件处理结束后再执行。
bool xq_track_probe(void) {
    if (!lab || !scripted || !passive || inMenu || probing || probeRequested) return false;
    probeRequested = YES;
    return true;
}
static void probeTrackingMode(void) {
    probeRequested = NO;
    probing = YES;
    trackingTicks = otherTicks = 0;
    const double start = CACurrentMediaTime();
    beginTracking(nil);
    @try {
        double end = start + 3.;
        while (!finishPump && CACurrentMediaTime() < end) {
            NSDate *until = [NSDate dateWithTimeIntervalSinceNow:MIN(.025, end - CACurrentMediaTime())];
            if (![NSRunLoop.mainRunLoop runMode:NSEventTrackingRunLoopMode beforeDate:until]) break;
        }
    } @finally {
        endTracking();
        probing = NO;
        fprintf(stderr,"XQ_TRACK seconds=%.6f tracking=%u other=%u\n",
            CACurrentMediaTime() - start, trackingTicks, otherTicks);
    }
}
// 回执已入队。只唤醒等待中的事件循环，避免重入控制器或抢在输入事件之前处理回执。
static BOOL waitingEvent;
static NSEvent *metalWake;
void xq_metal_wake(void) {
    if (!waitingEvent || inMenu || finishPump || metalWake) return;
    metalWake = [NSEvent otherEventWithType:NSEventTypeApplicationDefined
        location:NSZeroPoint modifierFlags:0 timestamp:CACurrentMediaTime()
        windowNumber:0 context:nil subtype:0 data1:0 data2:0];
    [NSApp postEvent:metalWake atStart:NO];
}
void xq_pump(double interval, const void *context, XQTick tick) {
    // 此时控制器已释放可变借用，尚未安装可重入的跟踪回调。
    if (!inMenu) deliverPanelFocus();
    tickContext = context;
    menuTick = tick;
    finishPump = NO;
    @try {
        if (inMenu) scheduleMenuTick(interval);
        else if (pendingMenu) xq_menu(pendingEnabled, pendingSnooze);
        if (probeRequested && !inMenu) {
            probeTrackingMode();
            return;
        }
        NSDate *until = interval > 0 ? [NSDate dateWithTimeIntervalSinceNow:interval] : NSDate.distantPast;
        waitingEvent = YES;
        NSEvent *event = [NSApp nextEventMatchingMask:NSEventMaskAny untilDate:until inMode:NSDefaultRunLoopMode dequeue:YES];
        waitingEvent = NO;
        if (event == metalWake) metalWake = nil;
        else if (event && !finishPump) [NSApp sendEvent:event];
        [NSApp updateWindows];
    } @finally {
        waitingEvent = NO;
        menuTick = NULL;
        tickContext = NULL;
        stopMenuTimer();
    }
}
void xq_close(ID key) {
    if (!key) forgetPanelFocus();
    NSPanel *win = surfaces[@(key)];
    XQView *web = (XQView *)pages[@(key)];
    web.localDocument = NO;
    [web.configuration.userContentController removeScriptMessageHandlerForName:@"xueqi"];
    web.navigationDelegate = nil;
    [web stopLoading];
    [web removeFromSuperview];
    win.delegate = nil;
    win.ignoresMouseEvents = YES;
    [win orderOut:nil];
    [win close];
    [surfaces removeObjectForKey:@(key)];
    [pages removeObjectForKey:@(key)];
}
void xq_stop(void) {
    forgetPanelFocus();
    queuedPanelOpens = 0;
    stopMenuTimer();
    trackingRoot = nil;
    inMenu = pendingMenu = probeRequested = NO;
    menuGeneration = menuDepth = 0;
    for (NSArray *pair in watchers) [(NSNotificationCenter *)pair[0] removeObserver:pair[1]];
    [watchers removeAllObjects];
    if (watchingHardware) CGDisplayRemoveReconfigurationCallback(hardwareChanged, NULL);
    watchingHardware = NO;
    lastScreenList = nil;
    [heartbeat invalidate];
    [pulseTimer invalidate];
    xq_disarm(true);
    for (NSNumber *key in surfaces.allKeys) xq_close(key.unsignedLongLongValue);
    [testPanel orderOut:nil];
    [testPanel close];
    [NSStatusBar.systemStatusBar removeStatusItem:tray];
    tray = nil;
    NSApp.delegate = nil;
}
// 同一个画布编号只能对应一种后端。硬件故障后本次运行不再重试设备。
static BOOL metalFailed;
bool xq_metal_current(XQMetalView *view) {
    return view && !metalFailed && surfaces[@(view.identifierNumber)].contentView == view;
}
bool xq_metal_active(ID key) {
    return key && [surfaces[@(key)].contentView isKindOfClass:XQMetalView.class];
}
void xq_metal_fail(void) {
    if (metalFailed) return;
    metalFailed = YES;
    for (NSNumber *key in surfaces) {
        if (xq_metal_active(key.unsignedLongLongValue))
            xq_native(Lost,key.unsignedLongLongValue,0,0,NULL);
    }
}
bool xq_metal_open(ID key, ID screen, XRect bounds, XQSlice shader, XQSlice atlas) {
    if (!key || metalFailed) return false;
    XQMetalView *view = [[XQMetalView alloc] initWithFrame:NSMakeRect(0,0,bounds.w,bounds.h) shader:shader atlas:atlas];
    if (!view) { xq_metal_fail(); return false; }
    NSPanel *win = makePanel(bounds,NO);
    view.identifierNumber = key;
    view.screenNumber = screen;
    win.contentView = view;
    win.ignoresMouseEvents = YES;
    surfaces[@(key)] = win;
    xq_native(Web,key,0,0,"{\"kind\":\"ready\",\"backend\":\"metal\"}");
    return true;
}
void xq_metal_draw(ID key,const XQDraw *f) {
    if (metalFailed) { xq_native(Lost,key,0,0,NULL); return; }
    XQMetalView *view = (XQMetalView *)surfaces[@(key)].contentView;
    [view submit:f];
}

void xq_create(ID key, ID screen, XRect bounds, const char *html) {
    if (surfaces[@(key)]) xq_close(key);
    BOOL panel = key == 0;
    uint8_t role = xq_bot_role(key);
    XQPanel *win = makePanel(bounds, panel || role == XQChat);
    WKWebViewConfiguration *cfg = [WKWebViewConfiguration new];
    cfg.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
    cfg.preferences.javaScriptCanOpenWindowsAutomatically = NO;
    [cfg.userContentController addScriptMessageHandler:bridge name:@"xueqi"];
    XQView *page = [[XQView alloc] initWithFrame:NSMakeRect(0,0,bounds.w,bounds.h) configuration:cfg];
    page.identifierNumber = key;
    page.screenNumber = screen;
    [page setValue:@NO forKey:@"drawsBackground"];
    page.underPageBackgroundColor = NSColor.clearColor;
    page.navigationDelegate = bridge;
    page.allowsBackForwardNavigationGestures = NO;
    page.allowsMagnification = NO;
    page.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    if (role) {
        win.botID = key;
        win.bubble = role == XQBubble;
        if (win.bubble) {
            win.level = NSScreenSaverWindowLevel + 2;
        } else {
            win.level = NSNormalWindowLevel;
            win.collectionBehavior = NSWindowCollectionBehaviorMoveToActiveSpace;
            win.styleMask |= NSWindowStyleMaskMiniaturizable;
            win.movable = YES;
        }
        win.delegate = bridge;
        win.contentView = page;
        win.ignoresMouseEvents = NO;
        removeWebDestinations(page);
    } else if (panel) {
        XQMaterial *material = [[XQMaterial alloc] initWithFrame:page.frame];
        material.material = NSVisualEffectMaterialHUDWindow;
        material.blendingMode = NSVisualEffectBlendingModeBehindWindow;
        material.state = NSVisualEffectStateActive;
        material.wantsLayer = YES;
        material.layer.cornerRadius = 18;
        material.layer.masksToBounds = YES;
        win.contentView = material;
        win.delegate = bridge;
        [material addSubview:page];
        removeWebDestinations(page);
        if (!lab || scripted) [material registerForDraggedTypes:@[NSPasteboardTypeFileURL]];
    } else {
        win.contentView = page;
        win.ignoresMouseEvents = YES;
    }
    pages[@(key)] = page;
    surfaces[@(key)] = win;
    [page loadHTMLString:[NSString stringWithUTF8String:html] baseURL:nil];
}
// 先核验本进程的画布表、实际窗口和页面归属，再做任何重定位。局部命中窗不在这个表里。
static BOOL ownsCanvas(ID key, NSPanel *win) {
    if (xq_metal_active(key)) {
        XQMetalView *view = (XQMetalView *)win.contentView;
        return inactivePanel(win) && view.identifierNumber == key && view.window == win;
    }
    XQView *page = (XQView *)pages[@(key)];
    return key && inactivePanel(win) && page && page.identifierNumber == key &&
        page == win.contentView && page.window == win;
}
static NSWindowCollectionBehavior skyBehavior(void) {
    return NSWindowCollectionBehaviorCanJoinAllSpaces | NSWindowCollectionBehaviorFullScreenAuxiliary |
        NSWindowCollectionBehaviorStationary | NSWindowCollectionBehaviorIgnoresCycle;
}
int xq_canvas(ID key,XRect *out) {
    NSPanel *win = surfaces[@(key)];
    if (xq_bot_role(key)) return 0;
    if (!ownsCanvas(key,win)) {
        // 即便页面对象丢失，表中本应用的旧窗也不能抢占桌面。
        if (key && win) { win.ignoresMouseEvents=YES; if (win.visible) [win orderOut:nil]; }
        return 0;
    }
    if (!win.ignoresMouseEvents || win.keyWindow || win.mainWindow) {
        win.ignoresMouseEvents=YES;
        if (win.visible) [win orderOut:nil];
        return 4;
    }
    if (!trustedGeometry()) return 5;
    if (!win.visible) return 3;
    if (!win.onActiveSpace) return 2;
    ID screen = xq_metal_active(key) ? ((XQMetalView *)win.contentView).screenNumber :
                                     ((XQView *)pages[@(key)]).screenNumber;
    if (!screen || screenIdentifier(win.screen) != screen) return 4;
    if (!isfinite(win.alphaValue) || fabs(win.alphaValue - (passive ? .01 : 1.)) > .00001 || win.opaque) return 4;
    if (win.level != NSScreenSaverWindowLevel || (win.collectionBehavior & skyBehavior())!=skyBehavior()) return 4;
    *out=global([win convertRectToScreen:win.contentView.frame]);
    return 1;
}
// 仅保留本次最外层菜单中的最后一次显式请求。弱引用和代次同时防止 0 号面板重建后串用。
static __weak NSPanel *focusPanel;
static __weak XQView *focusPage;
static ID focusAfter, focusHardware;
static NSRect focusFrame;
static double focusRequested;
static BOOL focusApproved;
static void forgetPanelFocus(void) {
    focusApproved = NO;
    focusAfter = 0;
    focusPanel = nil;
    focusPage = nil;
}
static void reservePanelFocus(void) {
    forgetPanelFocus();
    if (!inMenu || lab || passive || choosing || !trustedGeometry()) return;
    focusPanel = surfaces[@0];
    focusPage = (XQView *)pages[@0];
    focusHardware = publishedGeneration;
    focusAfter = menuGeneration + 1;
    focusRequested = CACurrentMediaTime();
}
static void workspaceActivated(void) {
    if (focusAfter && ![NSApp isActive]) forgetPanelFocus();
}
void xq_panel_focus_boundary(ID generation, bool allowed) {
    if (!focusAfter) return;
    if (!allowed || queuedPanelOpens || inMenu || generation != focusAfter || generation != menuGeneration) {
        forgetPanelFocus();
        return;
    }
    focusApproved = YES;
}
static BOOL focusTargetValid(NSPanel *win, XQView *page) {
    return focusAfter && win && page && !inMenu && !lab && !passive && !choosing && trustedGeometry() &&
        focusAfter == menuGeneration && focusHardware == publishedGeneration &&
        surfaces[@0] == win && pages[@0] == page && page.localDocument && page.window == win &&
        win.visible && win.onActiveSpace && win.canBecomeKeyWindow && !win.ignoresMouseEvents &&
        win.level == NSPopUpMenuWindowLevel && win.alphaValue > 0. && NSEqualRects(win.frame,focusFrame);
}
static void deliverPanelFocus(void) {
    if (!focusAfter) return;
    // 冷启动时最多等一秒确认面板已挂载，期间任何新输入都会使请求失效。
    if (!focusApproved && CACurrentMediaTime() - focusRequested < 1.) return;
    NSPanel *win = focusPanel;
    XQView *page = focusPage;
    BOOL approved = focusApproved;
    focusApproved = NO;
    // 跟踪期间有后续用户输入（包括移开鼠标）就不补抢焦点。只取间隔，不读键值或屏幕内容。
    double elapsed = CACurrentMediaTime() - focusRequested;
    double idle = CGEventSourceSecondsSinceLastEventType(kCGEventSourceStateCombinedSessionState,kCGAnyInputEventType);
    if (approved && elapsed >= 0 && elapsed <= 1. && isfinite(idle) && idle >= elapsed &&
        !NSEvent.pressedMouseButtons && focusTargetValid(win,page) && !win.keyWindow) {
        // 延后请求不强制覆盖另一个应用的激活。逐步重读，避免激活回调使窗口失效。
        [NSApp activateIgnoringOtherApps:NO];
        if (focusTargetValid(win,page)) [win makeKeyAndOrderFront:nil];
        if (focusTargetValid(win,page) && win.keyWindow) [win makeFirstResponder:page];
    }
    forgetPanelFocus();
}
typedef NS_ENUM(uint8_t, XQRequest) { XQDisplay, XQExplicit, XQMenu };
void xq_show(ID key, XRect bounds, bool visible, bool focus, XQRequest request) {
    XQPanel *win = (XQPanel *)surfaces[@(key)];
    // 跟踪结束前最后一拍的动作可能在闭合后才出队。即使已撤销也不能当作新请求。
    BOOL dispatched = !key && request == XQMenu && queuedPanelOpens;
    if (dispatched) queuedPanelOpens--;
    if (dispatched && focusAfter && !focusPanel && !focusPage) {
        focusPanel = win;
        focusPage = (XQView *)pages[@0];
    }
    if (!key && (!dispatched || !win || !visible || !focus)) forgetPanelFocus();
    if (!win) return;
    if (win.botID) {
        if (!visible || !trustedGeometry() || passive) {
            win.titlePress = nil;
            [win orderOut:nil];
            return;
        }
        if (!win.bubble && win.miniaturized) {
            if (!focus) return;
            [win deminiaturize:nil];
        }
        if (!NSEqualRects(win.frame,cocoa(bounds))) [win setFrame:cocoa(bounds) display:NO];
        // 浮窗只在点入编辑器时主动取焦。调整尺寸时保留已有的输入焦点。
        win.acceptsKey = !win.bubble || focus || win.keyWindow;
        if (focus && !inMenu) {
            forgetPanelFocus();
            if (!win.bubble) [NSApp activateIgnoringOtherApps:YES];
            [win makeKeyAndOrderFront:nil];
            [win makeFirstResponder:pages[@(key)]];
        } else if (win.bubble || !win.visible) {
            [win orderFrontRegardless];
        }
        return;
    }
    showingWindow++;
    if (key) {
        win.ignoresMouseEvents=YES;
        if (!trustedGeometry() || !ownsCanvas(key,win)) visible=false;
        if (visible) {
            if (win.keyWindow || win.mainWindow) [win orderOut:nil];
            win.opaque=NO;
            win.alphaValue=passive ? .01 : 1.;
            if (win.level!=NSScreenSaverWindowLevel) win.level=NSScreenSaverWindowLevel;
            if ((win.collectionBehavior & skyBehavior())!=skyBehavior()) win.collectionBehavior=skyBehavior();
        }
    }
    if (!visible) { if (win.visible) [win orderOut:nil]; showingWindow--; return; }
    if (!NSEqualRects(win.frame,cocoa(bounds))) [win setFrame:cocoa(bounds) display:NO];
    if (passive) win.alphaValue = 0.01;
    if (key > 0 || passive) {
        win.ignoresMouseEvents = YES;
        [win orderFrontRegardless];
    } else if (focus && !inMenu && !dispatched) {
        [NSApp activateIgnoringOtherApps:YES];
        [win makeKeyAndOrderFront:nil];
        [win makeFirstResponder:pages[@0]];
    } else {
        if (inMenu && focus && request == XQExplicit) reservePanelFocus();
        if (focusAfter) focusFrame = cocoa(bounds);
        [win orderFrontRegardless];
    }
    showingWindow--;
}
bool xq_bounds(ID key, XRect *out) {
    NSPanel *win = surfaces[@(key)];
    if (key && !xq_bot_role(key)) return xq_canvas(key,out)==1;
    if (!win || !win.visible) return false;
    *out = global([win convertRectToScreen:win.contentView.frame]);
    return true;
}
uint32_t xq_window_flags(ID key) {
    if (!scripted) return 0;
    NSPanel *win = surfaces[@(key)];
    if (!win) return 0;
    return (win.visible ? 1 : 0) | (win.ignoresMouseEvents ? 2 : 0) | (win.keyWindow ? 4 : 0) |
        (win.mainWindow ? 8 : 0) | (win.onActiveSpace ? 16 : 0) |
        (fabs(win.alphaValue - .01) < .00001 ? 32 : 0) |
        (win.level == NSScreenSaverWindowLevel ? 64 : 0) |
        ((win.collectionBehavior & NSWindowCollectionBehaviorFullScreenAuxiliary) ? 128 : 0);
}
bool xq_tray_bounds(XRect *out) {
    if (!tray.button.window.visible) return false;
    *out = global(tray.button.window.frame);
    return out->w > 0;
}
void xq_send(ID key, const uint8_t *bytes, size_t size) {
    WKWebView *page = pages[@(key)];
    if (!page) return;
    NSString *message = [[NSString alloc] initWithBytes:bytes length:size encoding:NSUTF8StringEncoding];
    [page callAsyncJavaScript:@"window.xqPacket(packet)" arguments:@{@"packet":message}
                      inFrame:nil inContentWorld:WKContentWorld.pageWorld completionHandler:nil];
}
static BOOL validFrame(NSRect r) {
    return r.size.width>0 && r.size.height>0 && isfinite(NSMinX(r)) && isfinite(NSMinY(r)) &&
        isfinite(NSMaxX(r)) && isfinite(NSMaxY(r));
}
// 仅在发布新快照时向 Quartz 复核。AppKit 临时漏列一整屏时，各行本身仍可能完全有效。
// 镜像副屏可由同组主屏代表。休眠不是拔线，不能根据 active 列表直接删旧屏。
static BOOL includesActiveScreens(NSSet<NSNumber *> *ids) {
    uint32_t count=0, actual=0;
    if (CGGetActiveDisplayList(0,NULL,&count)!=kCGErrorSuccess || !count || count==UINT32_MAX) return NO;
    CGDirectDisplayID *list=calloc((size_t)count+1,sizeof(*list));
    if (!list) return NO;
    BOOL ok=CGGetActiveDisplayList(count+1,list,&actual)==kCGErrorSuccess && count==actual;
    for (uint32_t i=0;ok && i<actual;++i) {
        if (list[i] && [ids containsObject:@(list[i])]) continue;
        CGDirectDisplayID primary=list[i] ? CGDisplayMirrorsDisplay(list[i]) : kCGNullDirectDisplay;
        ok=primary && [ids containsObject:@(primary)];
    }
    free(list);
    return ok;
}
static NSArray *readScreens(double *height, BOOL verifyActive) {
    scanningScreens = YES;
    nestedLayout = NO;
    NSMutableArray *result = [NSMutableArray array];
    NSMutableSet *ids = [NSMutableSet set];
    NSArray<NSScreen *> *screens = NSScreen.screens;
    *height = screens.firstObject.frame.size.height;
    completeScan = screens.count>0 && *height>0 && isfinite(*height);
    for (NSScreen *screen in screens) {
        NSNumber *number = @(screenIdentifier(screen));
        NSRect frame=screen.frame, work=screen.visibleFrame;
        double scale=screen.backingScaleFactor;
        NSInteger hz=screen.maximumFramesPerSecond;
        if (!number.unsignedIntValue ||
            [ids containsObject:number] || !validFrame(frame) ||
            !validFrame(work) || !NSIntersectsRect(frame,work) || !(scale>0) || !isfinite(scale) || hz<=0 ||
            (screen==screens.firstObject && frame.size.height!=*height)) {
            completeScan=NO;
            continue;
        }
        [ids addObject:number];
        [result addObject:@{@"id":number, @"bounds":rectangle(frame, *height), @"work":rectangle(work, *height),
            @"dpi":@(scale), @"windows":@NO, @"primary":(screen == screens.firstObject ? @YES : @NO),
            @"hz":@(hz)}];
    }
    if (completeScan && verifyActive && !includesActiveScreens(ids)) completeScan=NO;
    scanningScreens = NO;
    return result;
}
char *xq_monitors(void) {
    uint64_t generation=atomic_load(&hardwareGeneration);
    double height;
    NSArray *list = readScreens(&height, YES);
    char *json = completeScan && !nestedLayout && !showingWindow && !sessionAway && !sessionLocked ? encoded(list) : NULL;
    if (!json || generation!=deliveredGeneration || generation!=atomic_load(&hardwareGeneration)) {
        free(json);
        geometryTrusted=NO;
        lastScreenList = nil;
        invalidate();
        // 主动枚举内收到的提示也必须交给控制器。一次不稳定期只投递一次，避免永久重入自旋。
        if (nestedLayout && !pendingScanNotice) {
            pendingScanNotice=YES;
            xq_native(Screen,8 | (watchingHardware?16:0),0,0,"layout");
        }
        return NULL;
    }
    if (lastScreenList && ![lastScreenList isEqualToArray:list]) invalidate();
    primaryHeight = height;
    lastScreenList = list;
    publishedGeneration=generation;
    geometryTrusted=YES;
    pendingScanNotice=NO;
    return json;
}
// 只操作独立试跑自己的 AppKit 通知中心及本进程的渲染窗。不会发布系统或工作区通知。
bool xq_notice_probe(ID web, uint32_t kind) {
    if (!scripted) return false;
    if (kind == 2 || kind == 3) {
        screenNotice(kind == 2 ? "space" : "hardware", YES, nil);
        return true;
    }
    // 仅隔离回归时替换对照用的“上一次”值。当前枚举、真实窗和缓存保持不变。
    if (kind >= 5 && kind <= 11 && lastScreenList.count) {
        NSMutableArray *prior = [lastScreenList mutableCopy];
        NSMutableDictionary *entry = [prior.firstObject mutableCopy];
        if (kind == 5 || kind == 6) {
            NSString *field = kind == 5 ? @"bounds" : @"work";
            NSMutableDictionary *rect = [entry[field] mutableCopy];
            rect[@"x"] = @([rect[@"x"] doubleValue] - 1.);
            entry[field] = rect;
        } else if (kind == 7) entry[@"dpi"] = @([entry[@"dpi"] doubleValue] + .25);
        else if (kind == 8) entry[@"hz"] = @([entry[@"hz"] doubleValue] + 1.);
        else if (kind == 9) entry[@"id"] = @([entry[@"id"] unsignedLongLongValue] + 1);
        else if (kind == 10) [prior addObject:prior.firstObject];
        else entry[@"primary"] = @(![entry[@"primary"] boolValue]);
        prior[0] = entry;
        screenNotice("layout", YES, prior);
        return true;
    }
    if (kind == 4) {
        NSPanel *win = surfaces[@(web)];
        if (!web || !win.visible || !win.ignoresMouseEvents) return false;
        NSPoint p = win.frame.origin;
        [win setFrameOrigin:NSMakePoint(p.x + 7, p.y)];
        if (NSEqualPoints(win.frame.origin, p)) return false;
    } else if (kind != 1) return false;
    [NSNotificationCenter.defaultCenter postNotificationName:NSApplicationDidChangeScreenParametersNotification
        object:NSApp userInfo:@{@"xqIsolated":@YES}];
    return true;
}
static NSArray *windowInfo(void) {
    return CFBridgingRelease(CGWindowListCopyWindowInfo(kCGWindowListOptionOnScreenOnly|kCGWindowListExcludeDesktopElements, kCGNullWindowID));
}
void xq_windows(void *context, void (*add)(void *, ID, XRect)) {
    static NSSet *excluded;
    if (!excluded) excluded = [NSSet setWithArray:@[@"Window Server",@"Dock",@"Control Center",@"Notification Center",@"Spotlight",@"screencaptureui"]];
    pid_t own = NSProcessInfo.processInfo.processIdentifier;
    for (NSDictionary *d in windowInfo()) {
        if ([d[(id)kCGWindowLayer] intValue] != 0 || [d[(id)kCGWindowOwnerPID] intValue] == own) continue;
        NSNumber *alpha = d[(id)kCGWindowAlpha];
        if (alpha && alpha.doubleValue < .05) continue;
        CGRect r;
        if (!CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)d[(id)kCGWindowBounds], &r) || r.size.width<120 || r.size.height<60) continue;
        if ([excluded containsObject:d[(id)kCGWindowOwnerName]]) continue;
        add(context, [d[(id)kCGWindowNumber] unsignedLongLongValue], (XRect){r.origin.x,r.origin.y,r.size.width,r.size.height});
    }
}
bool xq_dock_refresh(void) {
    NSArray *info = windowInfo();
    if (!info) return false;
    dockWindows = [NSMutableSet set];
    aboveDock = [NSMutableSet set];
    int level = CGWindowLevelForKey(kCGDockWindowLevelKey);
    for (NSDictionary *d in info) {
        int z = [d[(id)kCGWindowLayer] intValue];
        if (z == level) [dockWindows addObject:d[(id)kCGWindowNumber]];
        if (z > level) [aboveDock addObject:d[(id)kCGWindowNumber]];
    }
    return true;
}
bool xq_dock_at(XPoint point) {
    if (!dockWindows.count) return false;
    NSPoint p = NSMakePoint(point.x, primaryHeight-point.y);
    NSInteger n = [NSWindow windowNumberAtPoint:p belowWindowWithWindowNumber:0];
    for (NSUInteger i=0; i<aboveDock.count && [aboveDock containsObject:@(n)]; i++) {
        NSInteger next = [NSWindow windowNumberAtPoint:p belowWindowWithWindowNumber:n];
        if (next == n) break;
        n = next;
    }
    return [dockWindows containsObject:@(n)];
}
bool xq_left_pressed(void) { return (NSEvent.pressedMouseButtons & 1) != 0; }
bool xq_cursor(XPoint *out) {
    if (inMenu) return false;
    CGEventRef event = CGEventCreate(NULL);
    if (!event) return false;
    CGPoint p = CGEventGetLocation(event);
    CFRelease(event);
    *out = (XPoint){p.x,p.y};
    return true;
}
double xq_idle(void) {
    double seconds = CGEventSourceSecondsSinceLastEventType(kCGEventSourceStateCombinedSessionState, kCGAnyInputEventType);
    return isfinite(seconds) && seconds >= 0 ? seconds : 0;
}
bool xq_display_awake(void) {
    CFDictionaryRef raw = NULL;
    if (IOPMCopyAssertionsStatus(&raw) != kIOReturnSuccess || !raw) return true;
    NSDictionary *status = CFBridgingRelease(raw);
    return [status[(__bridge NSString *)kIOPMAssertPreventUserIdleDisplaySleep] boolValue];
}
bool xq_front_fullscreen(void) {
    pid_t front = NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
    if (front <= 0 || front == getpid()) return false;
    for (NSDictionary *d in windowInfo()) {
        if ([d[(id)kCGWindowOwnerPID] intValue] != front || [d[(id)kCGWindowLayer] intValue] != 0 ||
            [d[(id)kCGWindowAlpha] doubleValue] < .05) continue;
        CGRect r;
        if (!CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)d[(id)kCGWindowBounds], &r)) continue;
        for (NSScreen *screen in NSScreen.screens) {
            CGRect bounds = CGDisplayBounds(screenIdentifier(screen));
            if (CGRectContainsRect(r, CGRectInset(bounds, 1., 1.))) return true;
        }
    }
    return false;
}
uint64_t xq_tomorrow(void) {
    NSCalendar *calendar = NSCalendar.currentCalendar;
    NSDate *day = [calendar dateByAddingUnit:NSCalendarUnitDay value:1 toDate:NSDate.date options:0];
    NSDate *morning = [calendar dateBySettingHour:8 minute:0 second:0 ofDate:day options:0];
    return (uint64_t)(morning.timeIntervalSince1970 * 1000.);
}
bool xq_login(bool enabled) {
    if (lab) return false;
    NSError *error = nil;
    SMAppService *service = SMAppService.mainAppService;
    if (enabled) {
        if (service.status == SMAppServiceStatusEnabled) return true;
        return [service registerAndReturnError:&error];
    }
    if (service.status == SMAppServiceStatusNotRegistered) return true;
    return [service unregisterAndReturnError:&error];
}
void xq_cancel_picker(void) {
    if (currentPicker && choosing) [currentPicker cancel:nil];
}
static void choosePaths(ID ticket, ID owner, uint8_t purpose) {
    NSPanel *window = surfaces[@(owner)];
    uint32_t event = owner ? Attachments : Picked;
    if (choosing || lab || !window.visible || (owner && xq_bot_role(owner) != XQChat)) {
        pathsEvent(event,ticket,@[],0,0);
        return;
    }
    invalidate();
    choosing = YES;
    NSOpenPanel *picker = [NSOpenPanel openPanel];
    currentPicker = picker;
    if (!picker) { choosing = NO; pathsEvent(event,ticket,@[],0,0); return; }
    picker.title = purpose == 3 ? @"选择项目文件夹" : purpose == 2 ? @"引用文件夹" :
        owner ? @"添加文本或图片到当前对话" : @"选择要更换图标的文件夹";
    picker.prompt = purpose == 3 ? @"选择项目" : purpose == 2 ? @"添加引用" : owner ? @"添加附件" : @"更换图标";
    picker.canChooseDirectories = purpose != 1;
    picker.resolvesAliases = NO;
    picker.canChooseFiles = purpose == 1;
    picker.allowsMultipleSelection = purpose <= 1;
    picker.canCreateDirectories = !owner;
    [picker beginSheetModalForWindow:window completionHandler:^(NSModalResponse result) {
        choosing = NO;
        currentPicker = nil;
        BOOL accepted = result == NSModalResponseOK && surfaces[@(owner)] == window && window.visible;
        pathsEvent(event,ticket,accepted ? picker.URLs : @[],0,0);
    }];
}
void xq_choose(ID ticket) { choosePaths(ticket,0,0); }
void xq_attach(ID ticket, ID owner, uint8_t purpose) { choosePaths(ticket,owner,purpose); }

// 只对本进程拥有的 NSWindow 派发程序事件，不改变系统光标，不发送全局事件。
@interface XQTest : NSView
@end
@implementation XQTest
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
- (void)mouseDown:(NSEvent *)event { clicks++; }
@end
void xq_underlay(XRect bounds) {
    if (!scripted) return;
    if (!testPanel) {
        testPanel = makePanel(bounds, NO);
        testPanel.ignoresMouseEvents = NO;
        testPanel.level = NSScreenSaverWindowLevel - 1;
        testPanel.backgroundColor = [NSColor colorWithWhite:.15 alpha:.03];
        testPanel.contentView = [[XQTest alloc] initWithFrame:NSMakeRect(0,0,bounds.w,bounds.h)];
    }
    clicks = 0;
    [testPanel setFrame:cocoa(bounds) display:NO];
    [testPanel orderFrontRegardless];
}
static NSInteger ownerAt(NSPoint p) {
    NSInteger n = [NSWindow windowNumberAtPoint:p belowWindowWithWindowNumber:0];
    if (hitPanel.visible && n == hitPanel.windowNumber) return 1;
    if (testPanel.visible && n == testPanel.windowNumber) return 2;
    return 0;
}
int xq_probe(int kind, XPoint p) {
    if (!scripted || !testPanel) return -1;
    NSPoint globalPoint = NSMakePoint(p.x, primaryHeight - p.y);
    if (!kind) return (int)ownerAt(globalPoint);
    if (kind == 9) return (int)clicks;
    if (kind == 10) return !NSApp.keyWindow && !NSApp.mainWindow && !testPanel.keyWindow && !hitPanel.keyWindow;
    if (kind == 11) return hitPanel.visible && !hitPanel.ignoresMouseEvents;
    if (kind == 8) {
        [testPanel orderOut:nil];
        return 0;
    }
    int target = kind == 2 || kind == 3 ? 1 : (int)ownerAt(globalPoint);
    // 下一点必须让底窗自己收到。若仍然命中靶窗，只记失败，不给它偷偷补一次按下。
    if (kind == 12) {
        if (target != 2) return target;
        kind = 1;
    }
    NSWindow *win = target == 1 ? hitPanel : target == 2 ? testPanel : nil;
    if (!win || !win.visible || win.ignoresMouseEvents) return -1;
    NSEventType type = kind == 1 ? NSEventTypeLeftMouseDown : kind == 2 ? NSEventTypeLeftMouseDragged : NSEventTypeLeftMouseUp;
    NSEvent *event = [NSEvent mouseEventWithType:type location:[win convertPointFromScreen:globalPoint]
        modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:win.windowNumber
        context:nil eventNumber:1 clickCount:1 pressure:kind == 3 ? 0 : 1];
    [win sendEvent:event];
    return target;
}
void xq_snapshot(ID key, const char *path) {
    if (!scripted) return;
    NSString *file = [NSString stringWithUTF8String:path];
    WKSnapshotConfiguration *options = [WKSnapshotConfiguration new];
    options.afterScreenUpdates = YES;
    [pages[@(key)] takeSnapshotWithConfiguration:options completionHandler:^(NSImage *image, NSError *err) {
        BOOL ok = NO;
        if (image && !err) {
            NSBitmapImageRep *rep = [NSBitmapImageRep imageRepWithData:image.TIFFRepresentation];
            NSData *png = [rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
            ok = [png writeToFile:file options:NSDataWritingWithoutOverwriting error:nil];
        }
        xq_native(Snapshot, key, ok, 0, file.lastPathComponent.UTF8String);
    }];
}
bool xq_icon(const char *folder, const uint8_t *data, size_t length) {
    if (lab) return false;
    NSString *path = [NSFileManager.defaultManager stringWithFileSystemRepresentation:folder length:strlen(folder)];
    NSImage *icon = nil;
    if (length) {
        icon = [[NSImage alloc] initWithData:[NSData dataWithBytes:data length:length]];
        if (!icon.valid) return false;
    }
    return [NSWorkspace.sharedWorkspace setIcon:icon forFile:path options:0];
}
uint8_t *xq_icon_copy(const char *folder, size_t *length) {
    if (lab) return NULL;
    NSString *path = [NSFileManager.defaultManager stringWithFileSystemRepresentation:folder length:strlen(folder)];
    NSImage *icon = [NSWorkspace.sharedWorkspace iconForFile:path];
    if (!icon.valid) return NULL;
    NSBitmapImageRep *bitmap = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL pixelsWide:512 pixelsHigh:512
        bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:0 bitsPerPixel:0];
    [NSGraphicsContext saveGraphicsState];
    NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithBitmapImageRep:bitmap];
    [icon drawInRect:NSMakeRect(0,0,512,512) fromRect:NSZeroRect operation:NSCompositingOperationCopy fraction:1];
    [NSGraphicsContext restoreGraphicsState];
    NSData *png = [bitmap representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
    if (!png.length) return NULL;
    uint8_t *bytes = malloc(png.length);
    if (!bytes) return NULL;
    memcpy(bytes, png.bytes, png.length);
    *length = png.length;
    return bytes;
}
