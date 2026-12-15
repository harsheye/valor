#import <AppKit/AppKit.h>

// Deliver one Finder selection as a single queue, including on cold launch.
typedef void (*OpenDocuments)(const char *const *, size_t);

@interface ValorDocuments : NSObject
@property(nonatomic) OpenDocuments deliver;
@end

@implementation ValorDocuments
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

void valor_install_documents(OpenDocuments callback) {
    @autoreleasepool {
        static ValorDocuments *receiver;
        receiver = [ValorDocuments new];
        receiver.deliver = callback;
        [[NSNotificationCenter defaultCenter] addObserver:receiver selector:@selector(install:)
            name:NSApplicationWillFinishLaunchingNotification object:nil];
    }
}
