#import <AppKit/AppKit.h>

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
