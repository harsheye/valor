#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#import "mac_disc.h"

bool valor_place_wallpaper(void) {
    if (![NSThread isMainThread]) return false;
    NSWindow *window = NSOpenGLContext.currentContext.view.window;
    NSScreen *primary = NSScreen.screens.firstObject;
    if (!primary || ![window.title isEqualToString:@"Valor Desktop Video"] ||
        (window.styleMask & NSWindowStyleMaskTitled)) return false;
    NSWindowLevel level = CGWindowLevelForKey(kCGDesktopWindowLevelKey) + 1;
    if (window.level != level) window.level = level;
    window.ignoresMouseEvents = YES;
    window.hasShadow = NO;
    window.excludedFromWindowsMenu = YES;
    window.hidesOnDeactivate = NO;
    if (!NSEqualRects(window.frame, primary.frame)) [window setFrame:primary.frame display:NO];
    return true;
}

bool valor_open_lastfm(const char *address) {
    @autoreleasepool {
        NSURL *url = [NSURL URLWithString:[NSString stringWithUTF8String:address]];
        if (![url.scheme isEqualToString:@"https"] || ![url.host isEqualToString:@"www.last.fm"]
            || ![url.path isEqualToString:@"/api/auth"]) return false;
        return [NSWorkspace.sharedWorkspace openURL:url];
    }
}

void valor_playback_badge(unsigned char state) {
    NSApp.dockTile.badgeLabel = state == 1 ? @"▶" : (state == 2 ? @"Ⅱ" : nil);
}

// Deliver one Finder selection as a single queue, including on cold launch.
typedef void (*WindowRestored)(void);
typedef void (*OpenDocuments)(const char *const *, size_t);

@interface ValorDocuments : NSObject
@property(nonatomic) OpenDocuments deliver;
@property(nonatomic) WindowRestored restored;
@property(nonatomic, weak) NSWindow *minimizedWindow;
@end

@implementation ValorDocuments
- (void)rememberMinimizedWindow:(NSNotification *)note {
    NSWindow *window = note.object;
    if (![window isKindOfClass:NSPanel.class] && !window.parentWindow) self.minimizedWindow = window;
}

- (void)didRestore:(NSNotification *)note {
    if (note.object != self.minimizedWindow) return;
    self.minimizedWindow = nil;
    // Wake the logic pass so egui clears its cached minimized flag as well.
    self.restored();
}

- (void)reactivate:(NSNotification *)note {
    // Command-Tab can activate the app without restoring its minimized window.
    NSWindow *window = self.minimizedWindow;
    if (window.miniaturized && !NSApp.keyWindow && !NSApp.modalWindow) {
        [window deminiaturize:nil];
        [window makeKeyAndOrderFront:nil];
    }
}

- (void)install:(NSNotification *)note {
    [[NSAppleEventManager sharedAppleEventManager] setEventHandler:self
        andSelector:@selector(open:reply:) forEventClass:kCoreEventClass
        andEventID:kAEOpenDocuments];
}

- (void)open:(NSAppleEventDescriptor *)event reply:(NSAppleEventDescriptor *)reply {
    NSAppleEventDescriptor *files = [event paramDescriptorForKeyword:keyDirectObject];
    NSMutableArray<NSURL *> *urls = [NSMutableArray array];
    for (NSInteger i = 1; i <= files.numberOfItems; i++) {
        NSURL *url = [[files descriptorAtIndex:i] coerceToDescriptorType:typeFileURL].fileURLValue;
        if (url.isFileURL) [urls addObject:url];
    }
    if (!urls.count) return;
    const char **paths = calloc(urls.count, sizeof(*paths));
    if (!paths) return;
    for (NSUInteger i = 0; i < urls.count; ++i) paths[i] = urls[i].fileSystemRepresentation;
    self.deliver(paths, urls.count);
    free(paths);
}
@end

void valor_install_documents(OpenDocuments callback, WindowRestored restored) {
    @autoreleasepool {
        static ValorDocuments *receiver;
        receiver = [ValorDocuments new];
        receiver.deliver = callback;
        receiver.restored = restored;
        [[NSNotificationCenter defaultCenter] addObserver:receiver selector:@selector(didRestore:)
            name:NSWindowDidDeminiaturizeNotification object:nil];
        [[NSNotificationCenter defaultCenter] addObserver:receiver selector:@selector(rememberMinimizedWindow:)
            name:NSWindowDidMiniaturizeNotification object:nil];
        [[NSNotificationCenter defaultCenter] addObserver:receiver selector:@selector(reactivate:)
            name:NSApplicationDidBecomeActiveNotification object:nil];
        [[NSNotificationCenter defaultCenter] addObserver:receiver selector:@selector(install:)
            name:NSApplicationWillFinishLaunchingNotification object:nil];
    }
}

#import <ServiceManagement/ServiceManagement.h>

// Query on launch, change registration only on an explicit preference change.
int valor_login_item(int requested) {
    @autoreleasepool {
        if (@available(macOS 13.0, *)) {
            SMAppService *service = SMAppService.mainAppService;
            if (requested >= 0) {
                NSError *error = nil;
                BOOL ok = requested ? [service registerAndReturnError:&error]
                                    : [service unregisterAndReturnError:&error];
                if (!ok && service.status != SMAppServiceStatusRequiresApproval) {
                    NSLog(@"Valor login item: %@", error.localizedDescription);
                    return -1;
                }
            }
            return (int)service.status;
        }
        return -2;
    }
}

// Finder drags suppress ordinary mouse-moved events. Return content coordinates
// in Cocoa points, measured from the top left like egui's viewport.
bool valor_finder_position(double *x, double *y) {
    @autoreleasepool {
        for (NSWindow *window in NSApp.orderedWindows) {
            NSView *view = window.contentView;
            if (!window.visible || !view) continue;
            NSPoint p = [view convertPoint:window.mouseLocationOutsideOfEventStream fromView:nil];
            if (!NSPointInRect(p, view.bounds)) continue;
            *x = p.x - NSMinX(view.bounds);
            *y = view.flipped ? p.y - NSMinY(view.bounds) : NSMaxY(view.bounds) - p.y;
            return true;
        }
        return false;
    }
}

// Only handle transport keys delivered to Valor while it is active.
static int pendingTransportKey;
int valor_transport_key(bool enabled) {
    static id monitor;
    if (!enabled && monitor) {
        [NSEvent removeMonitor:monitor];
        monitor = nil;
        pendingTransportKey = 0;
    }
    if (enabled && !monitor) {
        monitor = [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskSystemDefined
            handler:^NSEvent *(NSEvent *event) {
                if (event.subtype != 8 || !NSApp.active) return event;
                int key = (event.data1 >> 16) & 0xffff;
                int code = key == 16 ? 1 : (key == 17 || key == 19) ? 2 : (key == 18 || key == 20) ? 3 : 0;
                if (!code) return event;
                if (((event.data1 >> 8) & 0xff) == 0xa && !(event.data1 & 1)) pendingTransportKey = code;
                return nil;
            }];
    }
    int key = pendingTransportKey;
    pendingTransportKey = 0;
    return key;
}


// The player shares the main window with the library. Only change its
// Spaces membership while pinned, and never target a key dialog instead.
static __weak NSWindow *playerWindow;
static NSWindowCollectionBehavior originalBehavior;
static NSWindowLevel originalLevel;
static bool pinned;

void valor_set_window_pinned(bool enabled) {
    NSWindow *window = playerWindow;
    if (!window || enabled == pinned) return;
    pinned = enabled;
    if (!enabled) {
        window.collectionBehavior = originalBehavior;
        window.level = originalLevel;
        return;
    }

    originalLevel = window.level;
    originalBehavior = window.collectionBehavior;
    NSWindowCollectionBehavior behavior = originalBehavior;
    behavior &= ~(NSWindowCollectionBehaviorMoveToActiveSpace |
                  NSWindowCollectionBehaviorFullScreenPrimary |
                  NSWindowCollectionBehaviorFullScreenNone);
    behavior |= NSWindowCollectionBehaviorCanJoinAllSpaces |
                NSWindowCollectionBehaviorFullScreenAuxiliary;
    if (@available(macOS 13.0, *)) {
        behavior &= ~(NSWindowCollectionBehaviorPrimary | NSWindowCollectionBehaviorAuxiliary);
        behavior |= NSWindowCollectionBehaviorCanJoinAllApplications;
    }
    // AppKit evaluates eligibility for other apps' full-screen Spaces when
    // assigning the behavior. Restore the Dock and Cmd-Tab role immediately.
    BOOL restoreRegular = NSApp.activationPolicy == NSApplicationActivationPolicyRegular &&
        [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
    window.level = NSFloatingWindowLevel;
    window.collectionBehavior = behavior;
    if (restoreRegular) [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
}

// Keep AppKit's own buttons, tracking areas, keyboard behavior and zoom menu.
// The full-size content view draws underneath the transparent title bar.
void valor_position_window_buttons(void *viewPtr, double x, double y, bool hidden) {
    NSView *view = (__bridge NSView *)viewPtr;
    NSWindow *window = view.window;
    if (!window) return;
    if (playerWindow != window) {
        bool wasPinned = pinned;
        valor_set_window_pinned(false);
        playerWindow = window;
        pinned = false;
        valor_set_window_pinned(wasPinned);
    }
    NSWindowButton kinds[] = {NSWindowCloseButton, NSWindowMiniaturizeButton, NSWindowZoomButton};
    for (int i = 0; i < 3; i++) {
        NSButton *button = [window standardWindowButton:kinds[i]];
        if (button.hidden != hidden) button.hidden = hidden;
    }
    if (hidden || (window.styleMask & NSWindowStyleMaskFullScreen)) return;
    NSButton *close = [window standardWindowButton:NSWindowCloseButton];
    NSView *bar = close.superview;
    NSView *container = bar.superview;
    if (!container || !container.superview) return;

    // Keep the button hit areas inside their parent when moving the row down.
    CGFloat height = 2 * y;
    NSRect frame = container.frame;
    if (fabs(frame.size.height - height) > 0.25) {
        if (!container.superview.flipped) frame.origin.y = NSMaxY(frame) - height;
        frame.size.height = height;
        container.frame = frame;
        [container layoutSubtreeIfNeeded];
    }
    for (int i = 0; i < 3; i++) {
        NSButton *button = [window standardWindowButton:kinds[i]];
        if (!button.superview) continue;
        NSPoint target = NSMakePoint(x + i * 20., view.flipped ? y : NSHeight(view.bounds) - y);
        NSPoint center = [button.superview convertPoint:target fromView:view];
        NSRect b = button.frame;
        if (fabs(NSMidX(b) - center.x) > 0.25 || fabs(NSMidY(b) - center.y) > 0.25) {
            [button setFrameOrigin:NSMakePoint(center.x - NSWidth(b)/2., center.y - NSHeight(b)/2.)];
        }
    }
}
