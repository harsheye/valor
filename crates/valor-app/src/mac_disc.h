#import <Security/Security.h>
#import <dlfcn.h>

// VLC 3 C ABI. The optional runtime stays loaded while VLC owns worker threads.
static void *(*discNew)(int, const char *const *);
static void (*discRelease)(void *);
static void *(*mediaNew)(void *, const char *);
static void (*mediaRelease)(void *);
static void *(*playerNew)(void *);
static void (*playerRelease)(void *);
static void (*setView)(void *, void *);
static int (*discPlay)(void *);
static void (*discPause)(void *);
static void (*discStop)(void *);
static void (*navigate)(void *, unsigned);
static int (*discState)(void *);

static bool loadDiscEngine(void) {
    static bool ready;
    if (ready) return true;
    NSString *root = @"/Applications/VLC.app";
    NSString *plugins = NSProcessInfo.processInfo.environment[@"VLC_PLUGIN_PATH"];
    if (![plugins isEqualToString:[root stringByAppendingString:@"/Contents/MacOS/plugins"]]) return false;
    SecStaticCodeRef code = NULL;
    SecRequirementRef requirement = NULL;
    OSStatus status = SecStaticCodeCreateWithPath((__bridge CFURLRef)[NSURL fileURLWithPath:root], 0, &code);
    if (!status) status = SecRequirementCreateWithString(
        CFSTR("anchor apple generic and identifier \"org.videolan.vlc\" and certificate leaf[subject.OU] = \"75GAHG3SZQ\""),
        0, &requirement);
    if (!status) status = SecStaticCodeCheckValidity(code, kSecCSCheckNestedCode, requirement);
    if (code) CFRelease(code);
    if (requirement) CFRelease(requirement);
    if (status) { NSLog(@"Valor disc signature check failed (%d)", (int)status); return false; }
    if (!dlopen("/Applications/VLC.app/Contents/MacOS/lib/libvlccore.9.dylib", RTLD_NOW | RTLD_GLOBAL)) return false;
    void *lib = dlopen("/Applications/VLC.app/Contents/MacOS/lib/libvlc.5.dylib", RTLD_NOW | RTLD_LOCAL);
    if (!lib) return false;
#define DISC_BIND(field, name) if (!(field = dlsym(lib, "libvlc_" #name))) return false
    DISC_BIND(discNew, new);
    DISC_BIND(discRelease, release);
    DISC_BIND(mediaNew, media_new_location);
    DISC_BIND(mediaRelease, media_release);
    DISC_BIND(playerNew, media_player_new_from_media);
    DISC_BIND(playerRelease, media_player_release);
    DISC_BIND(setView, media_player_set_nsobject);
    DISC_BIND(discPlay, media_player_play);
    DISC_BIND(discPause, media_player_pause);
    DISC_BIND(discStop, media_player_stop);
    DISC_BIND(navigate, media_player_navigate);
    DISC_BIND(discState, media_player_get_state);
#undef DISC_BIND
    ready = true;
    return true;
}

static void *newDiscInstance(bool system) {
    NSString *language = system ? [NSLocale componentsFromLocaleIdentifier:
        NSLocale.preferredLanguages.firstObject ?: @"en"][NSLocaleLanguageCode] : @"en";
    if (!language || ![language length] || language.length > 3 ||
        [language rangeOfCharacterFromSet:[NSCharacterSet characterSetWithCharactersInString:@"abcdefghijklmnopqrstuvwxyz"].invertedSet].location != NSNotFound)
        language = @"en";
    NSString *option = [@"--menu-language=" stringByAppendingString:language];
    const char *args[] = {"--ignore-config", "--quiet", "--no-media-library", "--dvdnav-menu",
                          "--bluray-menu", option.UTF8String};
    return discNew(6, args);
}

bool valor_disc_probe(bool system) {
    @autoreleasepool {
        if (!loadDiscEngine()) return false;
        void *instance = newDiscInstance(system);
        if (!instance) return false;
        discRelease(instance);
        return true;
    }
}

@interface ValorDiscWindow : NSWindow <NSWindowDelegate>
@property(nonatomic) void *player;
@property(nonatomic, strong) NSTimer *monitor;
@end

static ValorDiscWindow *activeDisc;

@implementation ValorDiscWindow
- (void)keyDown:(NSEvent *)event {
    if (!_player) return;
    unsigned action;
    switch (event.keyCode) {
        case 36: case 76: action = 0; break;
        case 126: action = 1; break;
        case 125: action = 2; break;
        case 123: action = 3; break;
        case 124: action = 4; break;
        case 46: action = 5; break;
        case 49: discPause(_player); return;
        case 53: [self close]; return;
        default: [super keyDown:event]; return;
    }
    navigate(_player, action);
}
- (void)windowWillClose:(NSNotification *)notification {
    [_monitor invalidate];
    self.monitor = nil;
    void *player = _player;
    _player = NULL;
    if (self.sheetParent) [self.sheetParent endSheet:self];
    // libVLC may synchronously dispatch video teardown to the main queue.
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        if (player) { discStop(player); playerRelease(player); }
        dispatch_async(dispatch_get_main_queue(), ^{ if (activeDisc == self) activeDisc = nil; });
    });
}
@end

int valor_disc_open(const char *path, bool system) {
    if (!NSThread.isMainThread || !path) return 1;
    if (activeDisc) { [activeDisc makeKeyAndOrderFront:nil]; return 3; }
    NSString *source = [NSString stringWithUTF8String:path].stringByResolvingSymlinksInPath;
    BOOL directory = NO;
    NSFileManager *fs = NSFileManager.defaultManager;
    if (!source.isAbsolutePath || ![fs fileExistsAtPath:source isDirectory:&directory]) return 1;
    if (directory && [@[@"VIDEO_TS", @"BDMV"] containsObject:source.lastPathComponent.uppercaseString])
        source = source.stringByDeletingLastPathComponent;
    BOOL bluray = [fs fileExistsAtPath:[source stringByAppendingPathComponent:@"BDMV/index.bdmv"]];
    if (directory && !bluray && ![fs fileExistsAtPath:[source stringByAppendingPathComponent:@"VIDEO_TS/VIDEO_TS.IFO"]]) return 1;
    if (!directory && (![source.pathExtension.lowercaseString isEqualToString:@"iso"] ||
        ![[fs attributesOfItemAtPath:source error:nil].fileType isEqual:NSFileTypeRegular])) return 1;
    if (!loadDiscEngine()) return 2;
    void *engine = newDiscInstance(system);
    if (!engine) return 3;
    NSString *url = [NSURL fileURLWithPath:source].absoluteString;
    if (directory) url = [(bluray ? @"bluray" : @"dvd") stringByAppendingString:[url substringFromIndex:4]];
    void *media = mediaNew(engine, url.UTF8String);
    void *player = media ? playerNew(media) : NULL;
    if (media) mediaRelease(media);
    discRelease(engine);
    if (!player) return 3;
    NSWindow *parent = NSApp.keyWindow;
    NSSize size = parent ? parent.contentView.bounds.size : NSScreen.mainScreen.visibleFrame.size;
    activeDisc = [[ValorDiscWindow alloc] initWithContentRect:NSMakeRect(0,0,size.width * .85,size.height * .85)
        styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable | NSWindowStyleMaskResizable
        backing:NSBackingStoreBuffered defer:NO];
    activeDisc.releasedWhenClosed = NO;
    activeDisc.player = player;
    activeDisc.delegate = activeDisc;
    activeDisc.title = @"Valor Disc — Arrows to navigate · Return to select · M for menu · Space to pause · Esc to close";
    activeDisc.backgroundColor = NSColor.blackColor;
    setView(player, (__bridge void *)activeDisc.contentView);
    if (parent) [parent beginSheet:activeDisc completionHandler:nil];
    else { [activeDisc center]; [activeDisc makeKeyAndOrderFront:nil]; }
    if (discPlay(player)) { [activeDisc close]; return 3; }
    activeDisc.monitor = [NSTimer scheduledTimerWithTimeInterval:0.5 repeats:YES block:^(NSTimer *timer) {
        if (!activeDisc.player) return;
        int state = discState(activeDisc.player);
        if (state == 6 || state == 7) {
            [activeDisc close];
            if (state == 7) {
                NSLog(@"Valor disc engine reported a playback error");
                NSAlert *alert = [NSAlert new];
                alert.messageText = @"Cannot play this disc";
                alert.informativeText = @"Check that the disc is readable and its format is supported.";
                [alert runModal];
            }
        }
    }];
    return 0;
}
