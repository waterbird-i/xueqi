// 仅素材变更时在 macOS 手动运行，应用启动不创建用于生成图集的网页。
// clang -fobjc-arc -fblocks -framework AppKit -framework WebKit tools/metal-atlas.m -o "$TMPDIR/metal-atlas"
#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>

static NSString *readSource(NSString *path) {
    NSError *error = nil;
    NSString *s = [NSString stringWithContentsOfFile:path encoding:NSUTF8StringEncoding error:&error];
    if (!s) { NSLog(@"%@",error); exit(1); }
    return s;
}

@interface Atlas : NSObject <WKNavigationDelegate>
@end
@implementation Atlas
- (void)webView:(WKWebView *)page didFinishNavigation:(WKNavigation *)nav {
    NSMutableString *js = [NSMutableString stringWithString:@"(() => {"];
    NSString *notes = [readSource(@"src/festive.rs") componentsSeparatedByString:@"pub const NOTES:"].lastObject;
    notes = [[[notes componentsSeparatedByString:@"= ["] objectAtIndex:1] componentsSeparatedByString:@"];"].firstObject;
    [js appendFormat:@"window.xqNotes = [%@];",notes];
    for (NSString *name in @[@"dodoArt", @"winterArt", @"atlas"]) {
        NSString *src = readSource([NSString stringWithFormat:@"view/%@.js",name]);
        [js appendString:@"(() => {\n"];
        for (NSString *line in [src componentsSeparatedByString:@"\n"]) {
            if ([line hasPrefix:@"import "] || [line hasPrefix:@"export {"]) continue;
            [js appendFormat:@"%@\n",[line hasPrefix:@"export "] ? [line substringFromIndex:7] : line];
        }
        NSString *symbol = [name isEqual:@"atlas"] ? @"buildAtlas" :
                           [name isEqual:@"winterArt"] ? @"winterAtlas" : @"INK_TILE";
        [js appendFormat:@"window.%@ = %@;})();",symbol,symbol];
    }
    [js appendString:@"const {canvas,regions}=buildAtlas();return [canvas.toDataURL(),regions];})()"];
    [page evaluateJavaScript:js completionHandler:^(NSArray *out, NSError *error) {
        if (error) { NSLog(@"%@",error); exit(1); }
        NSData *png = [[NSData alloc] initWithBase64EncodedString:[out[0] componentsSeparatedByString:@","].lastObject options:0];
        NSData *json = [NSJSONSerialization dataWithJSONObject:out[1] options:NSJSONWritingSortedKeys error:nil];
        if (!png.length || ![png writeToFile:@"assets/metal-atlas.png" atomically:YES] ||
            ![json writeToFile:@"assets/metal-regions.json" atomically:YES]) exit(1);
        exit(0);
    }];
}
@end

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyProhibited];
        WKWebViewConfiguration *cfg = [WKWebViewConfiguration new];
        cfg.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
        WKWebView *page = [[WKWebView alloc] initWithFrame:NSMakeRect(0,0,1,1) configuration:cfg];
        __attribute__((objc_precise_lifetime)) Atlas *delegate = [Atlas new];
        page.navigationDelegate = delegate;
        [page loadHTMLString:@"<!doctype html>" baseURL:nil];
        [NSApp run];
    }
    return 1;
}
