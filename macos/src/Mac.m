#import <Carbon/Carbon.h>
#import <Cocoa/Cocoa.h>
#import <ImageIO/ImageIO.h>
#import <QuartzCore/QuartzCore.h>
#import <Security/Security.h>
#include <sys/file.h>
#include <unistd.h>
#import "Updates.h"
#import "PanelState.h"

typedef struct Store Store;
extern Store *pc_open(const char *, const void *);
extern void pc_close(Store *);
extern int pc_status(Store *);
extern size_t pc_count(Store *);
extern const void *pc_get(Store *, size_t, size_t *, bool *);
extern bool pc_put(Store *, bool, const void *, size_t);
extern const void *pc_text(Store *, size_t, size_t *);
extern bool pc_clear(Store *);
extern bool pc_delete(Store *, size_t);

static NSString *const title = @"Private Clipboard";
static NSString *const identifier = @"com.sentinel95.privateclipboard";
static const size_t MiB = 1024 * 1024;

// SMAppService is present on macOS 13+. Load by name to support older build SDKs.
@protocol LoginItem
+ (id<LoginItem>)mainAppService;
- (NSInteger)status;
- (BOOL)registerAndReturnError:(NSError **)error;
- (BOOL)unregisterAndReturnError:(NSError **)error;
@end

static NSData *storageKey(BOOL allowNew) {
    NSDictionary *attributes = @{
        (__bridge id)kSecClass : (__bridge id)kSecClassGenericPassword,
        (__bridge id)kSecAttrService : identifier,
        (__bridge id)kSecAttrAccount : @"History key"
    };
    NSMutableDictionary *query = attributes.mutableCopy;
    query[(__bridge id)kSecReturnData] = @YES;
    CFTypeRef ref = NULL;
    OSStatus status = SecItemCopyMatching((__bridge CFDictionaryRef)query, &ref);
    NSData *found = CFBridgingRelease(ref);
    if (status == errSecSuccess)
        return found.length == 32 ? found : nil;
    if (status != errSecItemNotFound || !allowNew)
        return nil;
    NSMutableData *bytes = [NSMutableData dataWithLength:32];
    if (SecRandomCopyBytes(kSecRandomDefault, 32, bytes.mutableBytes) != errSecSuccess)
        return nil;
    NSMutableDictionary *item = attributes.mutableCopy;
    item[(__bridge id)kSecValueData] = bytes;
    item[(__bridge id)kSecAttrLabel] = @"Private Clipboard history";
    if (SecItemAdd((__bridge CFDictionaryRef)item, NULL) != errSecSuccess)
        return nil;
    return bytes;
}
static NSData *atIndex(Store *s, NSUInteger n, BOOL *isImage) {
    size_t len = 0;
    bool img = false;
    const void *p = pc_get(s, n, &len, &img);
    *isImage = img;
    // The next image lookup may release the Rust cache. Give AppKit its own bytes.
    return p ? [NSData dataWithBytes:p length:len] : nil;
}
static NSImage *thumbnail(NSData *png, NSString **info) {
    CGImageSourceRef src = CGImageSourceCreateWithData((__bridge CFDataRef)png, NULL);
    if (!src)
        return nil;
    NSDictionary *prop = CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(src, 0, NULL));
    *info = [NSString stringWithFormat:@"%@ × %@ px", prop[(__bridge id)kCGImagePropertyPixelWidth],
                                       prop[(__bridge id)kCGImagePropertyPixelHeight]];
    NSDictionary *opts = @{
        (__bridge id)kCGImageSourceCreateThumbnailFromImageAlways : @YES,
        (__bridge id)kCGImageSourceThumbnailMaxPixelSize : @160
    };
    CGImageRef img = CGImageSourceCreateThumbnailAtIndex(src, 0, (__bridge CFDictionaryRef)opts);
    CFRelease(src);
    if (!img)
        return nil;
    NSImage *result = [[NSImage alloc] initWithCGImage:img size:NSZeroSize];
    CGImageRelease(img);
    return result;
}
static NSData *normalizedImage(NSData *bytes) {
    if (!bytes.length || bytes.length > 160 * MiB)
        return nil;
    CGImageSourceRef src = CGImageSourceCreateWithData((__bridge CFDataRef)bytes, NULL);
    if (!src)
        return nil;
    NSDictionary *props = CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(src, 0, NULL));
    NSUInteger w = [props[(__bridge id)kCGImagePropertyPixelWidth] unsignedIntegerValue];
    NSUInteger h = [props[(__bridge id)kCGImagePropertyPixelHeight] unsignedIntegerValue];
    NSData *png = nil;
    if (w && h && w <= 16384 && h <= 16384 && w * h <= 36000000) {
        NSDictionary *opts = @{
            (__bridge id)kCGImageSourceCreateThumbnailFromImageAlways : @YES,
            (__bridge id)kCGImageSourceCreateThumbnailWithTransform : @YES,
            (__bridge id)kCGImageSourceThumbnailMaxPixelSize : @(MAX(w, h))
        };
        CGImageRef img = CGImageSourceCreateThumbnailAtIndex(src, 0, (__bridge CFDictionaryRef)opts);
        if (img) {
            NSBitmapImageRep *rep = [[NSBitmapImageRep alloc] initWithCGImage:img];
            png = [rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
            CGImageRelease(img);
        }
    }
    CFRelease(src);
    return png.length <= 48 * MiB ? png : nil;
}
static NSData *readCopy(NSPasteboard *pb, BOOL *image) {
    NSArray *types = pb.types;
    NSString *kind = [pb availableTypeFromArray:@[
        NSPasteboardTypePNG, NSPasteboardTypeTIFF, @"public.jpeg", @"public.heic", @"org.webmproject.webp"
    ]];
    if (kind) {
        *image = YES;
        return normalizedImage([pb dataForType:kind]);
    }
    if ([types containsObject:NSPasteboardTypeFileURL]) {
        NSArray *items = [pb readObjectsForClasses:@[ NSURL.class ]
                                           options:@{
                                               NSPasteboardURLReadingFileURLsOnlyKey : @YES
                                           }];
        if (items.count != 1)
            return nil;
        NSURL *url = items.firstObject;
        if (![@[ @"png", @"jpg", @"jpeg", @"webp", @"bmp", @"heic", @"tif", @"tiff" ]
                containsObject:url.pathExtension.lowercaseString])
            return nil;
        NSDictionary *info = [url resourceValuesForKeys:@[
            NSURLIsRegularFileKey, NSURLIsSymbolicLinkKey, NSURLVolumeIsLocalKey, NSURLIsUbiquitousItemKey,
            NSURLFileSizeKey
        ]
                                                  error:NULL];
        if (![info[NSURLIsRegularFileKey] boolValue] || [info[NSURLIsSymbolicLinkKey] boolValue] ||
            ![info[NSURLVolumeIsLocalKey] boolValue] || [info[NSURLIsUbiquitousItemKey] boolValue] ||
            [info[NSURLFileSizeKey] unsignedLongLongValue] > 48 * MiB)
            return nil;
        *image = YES;
        return normalizedImage([NSData dataWithContentsOfURL:url]);
    }
    *image = NO;
    NSData *text = [[pb stringForType:NSPasteboardTypeString] dataUsingEncoding:NSUTF8StringEncoding];
    return text.length <= 2 * MiB ? text : nil;
}
static BOOL privateType(NSPasteboard *pb) {
    for (NSString *name in pb.types) {
        if ([@[
                @"org.nspasteboard.ConcealedType", @"org.nspasteboard.TransientType",
                @"org.nspasteboard.AutoGeneratedType", @"com.agilebits.onepassword",
                @"com.typeit4me.clipping"
            ] containsObject:name])
            return YES;
    }
    return NO;
}
static NSTextField *label(NSString *s, NSRect frame, CGFloat size, NSFontWeight weight) {
    NSTextField *f = [NSTextField labelWithString:s];
    f.frame = frame;
    f.font = [NSFont systemFontOfSize:size weight:weight];
    f.lineBreakMode = NSLineBreakByTruncatingTail;
    return f;
}
static NSImage *symbol(NSString *name, NSString *desc) {
    return [NSImage imageWithSystemSymbolName:name accessibilityDescription:desc];
}
@interface ClipboardPanel : NSPanel
@end
@implementation ClipboardPanel
- (BOOL)canBecomeKeyWindow {
    return YES;
}
@end

@interface Controller : NSObject <NSApplicationDelegate, NSTableViewDataSource, NSTableViewDelegate,
                                  NSWindowDelegate, NSSearchFieldDelegate>
@end
@implementation Controller {
    Store *store;
    NSStatusItem *status;
    ClipboardPanel *panel;
    NSTableView *table;
    NSSearchField *search;
    NSTextField *total, *empty, *hint;
    NSButton *gear, *clearButton;
    NSArray<NSNumber *> *index;
    NSCache *thumbs;
    NSInteger last, nowChange;
    NSData *now;
    BOOL paused, showMenu, alertOpen, installFailed;
    NSRunningApplication *previous;
    EventHotKeyRef shortcut;
    EventHandlerRef handler;
    NSInteger combo;
    id eventMonitor;
    id<LoginItem> login;
    NSTimer *timer, *updateTimer;
    NSURLSessionDataTask *checkTask;
    NSString *availableVersion;
    BOOL historyOpen;
    int lockFD;
}
static OSStatus hotkeyHandler(EventHandlerCallRef call, EventRef event, void *ctx) {
    EventHotKeyID key = {0};
    if (GetEventParameter(event, kEventParamDirectObject, typeEventHotKeyID, NULL, sizeof(key), NULL,
                          &key) != noErr ||
        key.signature != 0x50434C50)
        return eventNotHandledErr;
    Controller *owner = (__bridge Controller *)ctx;
    dispatch_async(dispatch_get_main_queue(), ^{
      [owner toggle:nil];
    });
    return noErr;
}
- (void)applicationDidFinishLaunching:(NSNotification *)n {
    lockFD = -1;
    NSFileManager *fm = NSFileManager.defaultManager;
    NSURL *root =
        [[fm URLsForDirectory:NSApplicationSupportDirectory inDomains:NSUserDomainMask].firstObject
            URLByAppendingPathComponent:@"Private Clipboard"
                            isDirectory:YES];
    BOOL ready = [fm createDirectoryAtURL:root
              withIntermediateDirectories:YES
                               attributes:@{NSFilePosixPermissions : @0700}
                                    error:nil];
    if (ready) {
        lockFD = open([root URLByAppendingPathComponent:@"running.lock"].fileSystemRepresentation,
                      O_RDWR | O_CREAT | O_CLOEXEC | O_NOFOLLOW, 0600);
        if (lockFD < 0)
            ready = NO;
        else if (flock(lockFD, LOCK_EX | LOCK_NB) != 0) {
            [NSApp terminate:nil];
            return;
        }
    }
    NSURL *url = [root URLByAppendingPathComponent:@"History.sealed"];
    NSData *key = ready ? storageKey(![fm fileExistsAtPath:url.path]) : nil;
    store = pc_open(url.fileSystemRepresentation, key.bytes);
    NSUserDefaults *prefs = NSUserDefaults.standardUserDefaults;
    paused = [prefs boolForKey:@"Paused"];
    combo = [prefs integerForKey:@"Shortcut"];
    if (combo < 0 || combo > 2)
        combo = 0;
    thumbs = [NSCache new];
    thumbs.countLimit = 32; // Decoded previews only, independent of saved history.
    last = NSPasteboard.generalPasteboard.changeCount;
    Class provider = NSClassFromString(@"SMAppService");
    if ([provider respondsToSelector:@selector(mainAppService)])
        login = [(id)provider mainAppService];
    status = [NSStatusBar.systemStatusBar statusItemWithLength:NSSquareStatusItemLength];
    status.button.toolTip = title;
    status.button.target = self;
    status.button.action = @selector(toggle:);
    [status.button sendActionOn:NSEventMaskLeftMouseDown | NSEventMaskRightMouseUp];
    [self setIcon];
    [self makePanel];
    EventTypeSpec spec = {kEventClassKeyboard, kEventHotKeyPressed};
    InstallApplicationEventHandler(NewEventHandlerUPP(hotkeyHandler), 1, &spec, (__bridge void *)self,
                                   &handler);
    [self bindShortcut];
    __weak Controller *weak = self;
    NSEventMask input = NSEventMaskKeyDown | NSEventMaskLeftMouseDown |
                        NSEventMaskRightMouseDown | NSEventMaskOtherMouseDown;
    eventMonitor = [NSEvent addLocalMonitorForEventsMatchingMask:input handler:^NSEvent *(NSEvent *e) {
        if (e.type == NSEventTypeKeyDown)
            return [weak handleKey:e] ? nil : e;
        [weak handleLocalClick:e];
        return e;
    }];
    timer = [NSTimer scheduledTimerWithTimeInterval:0.4
                                            repeats:YES
                                              block:^(NSTimer *t) {
                                                [weak poll];
                                              }];
    // A keyboard app switch can leave the pointer parked over the menu-bar icon.
    [NSWorkspace.sharedWorkspace.notificationCenter addObserver:self
        selector:@selector(otherAppActivated:) name:NSWorkspaceDidActivateApplicationNotification object:nil];
    [self scheduleUpdates];
    if (![prefs boolForKey:@"Launched"] || pc_status(store) || installFailed) {
        [prefs setBool:YES forKey:@"Launched"];
        [self changePanel:PCShow explicit:NO];
    }
}
- (BOOL)applicationShouldHandleReopen:(NSApplication *)sender hasVisibleWindows:(BOOL)visible {
    if (store && !historyOpen && !showMenu && !alertOpen)
        [self changePanel:PCShow explicit:YES];
    return NO;
}
- (void)applicationWillTerminate:(NSNotification *)n {
    [NSWorkspace.sharedWorkspace.notificationCenter removeObserver:self];
    [timer invalidate];
    [updateTimer invalidate];
    [checkTask cancel];
    if (shortcut)
        UnregisterEventHotKey(shortcut);
    if (handler)
        RemoveEventHandler(handler);
    if (eventMonitor)
        [NSEvent removeMonitor:eventMonitor];
    if (store) {
        pc_close(store);
        store = NULL;
    }
    if (lockFD >= 0)
        close(lockFD);
}
- (void)bindShortcut {
    if (shortcut) {
        UnregisterEventHotKey(shortcut);
        shortcut = NULL;
    }
    installFailed = NO;
    if (combo == 2)
        return;
    EventHotKeyID key = {0x50434C50, 1};
    UInt32 mods = optionKey | (combo ? controlKey : cmdKey);
    installFailed = !handler || RegisterEventHotKey(kVK_ANSI_V, mods, key, GetApplicationEventTarget(), 0,
                                                    &shortcut) != noErr;
}
- (void)setIcon {
    NSImage *mark = symbol(paused ? @"pause.circle" : availableVersion ? @"arrow.down.circle" : @"doc.on.clipboard", title).copy;
    mark.template = YES;
    status.button.image = mark;
}
- (void)makePanel {
    panel = [[ClipboardPanel alloc] initWithContentRect:NSMakeRect(0, 0, 392, 470)
                                              styleMask:NSWindowStyleMaskBorderless
                                                backing:NSBackingStoreBuffered
                                                  defer:NO];
    panel.title = title;
    panel.opaque = NO;
    panel.backgroundColor = NSColor.clearColor;
    panel.hasShadow = YES;
    panel.releasedWhenClosed = NO;
    panel.level = NSFloatingWindowLevel;
    panel.collectionBehavior =
        NSWindowCollectionBehaviorCanJoinAllSpaces | NSWindowCollectionBehaviorFullScreenAuxiliary;
    panel.delegate = self;
    panel.hidesOnDeactivate = NO;
    panel.animationBehavior = NSWindowAnimationBehaviorNone;
    NSVisualEffectView *v = [[NSVisualEffectView alloc] initWithFrame:panel.contentView.bounds];
    v.wantsLayer = YES;
    v.layer.cornerRadius = 15;
    v.layer.masksToBounds = YES;
    v.material = NSVisualEffectMaterialPopover;
    v.state = NSVisualEffectStateActive;
    panel.contentView = v;
    // Use the bundled artwork here even if Finder has cached a previous version.
    NSURL *art = [NSBundle.mainBundle URLForResource:@"PrivateClipboardMono" withExtension:@"icns"];
    NSImage *mono = art ? [[NSImage alloc] initWithContentsOfURL:art] : nil;
    NSImageView *icon = [NSImageView imageViewWithImage:mono ?: symbol(@"doc.on.clipboard", title)];
    icon.imageScaling = NSImageScaleProportionallyUpOrDown;
    icon.frame = NSMakeRect(9, 418, 46, 46);
    [v addSubview:icon];
    [v addSubview:label(title, NSMakeRect(58, 439, 152, 22), 16, NSFontWeightSemibold)];
    total = label(@"", NSMakeRect(58, 419, 154, 18), 12, NSFontWeightRegular);
    total.textColor = NSColor.secondaryLabelColor;
    [v addSubview:total];
    clearButton = [NSButton buttonWithTitle:@"Clear History" target:self action:@selector(clear:)];
    clearButton.frame = NSMakeRect(214, 423, 126, 32);
    clearButton.toolTip = @"Clear all saved text and images, including hidden search results";
    clearButton.enabled = NO;
    [v addSubview:clearButton];
    gear = [NSButton buttonWithImage:symbol(@"ellipsis.circle", @"Settings")
                              target:self
                              action:@selector(menu:)];
    gear.frame = NSMakeRect(344, 424, 31, 30);
    gear.bordered = NO;
    gear.toolTip = @"Settings";
    [v addSubview:gear];
    search = [[NSSearchField alloc] initWithFrame:NSMakeRect(15, 384, 362, 26)];
    search.placeholderString = @"Search history";
    search.delegate = self;
    search.sendsSearchStringImmediately = YES;
    search.recentsAutosaveName = nil;
    search.maximumRecents = 0;
    search.accessibilityLabel = @"Search clipboard history";
    [v addSubview:search];
    NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:NSMakeRect(8, 39, 376, 333)];
    scroll.hasVerticalScroller = YES;
    scroll.autohidesScrollers = YES;
    scroll.drawsBackground = NO;
    table = [[NSTableView alloc] initWithFrame:scroll.bounds];
    table.headerView = nil;
    table.style = NSTableViewStylePlain;
    table.backgroundColor = NSColor.clearColor;
    table.rowHeight = 61;
    table.intercellSpacing = NSMakeSize(0, 5);
    table.selectionHighlightStyle = NSTableViewSelectionHighlightStyleRegular;
    NSTableColumn *column = [[NSTableColumn alloc] initWithIdentifier:@"clip"];
    column.width = 376;
    column.resizingMask = NSTableColumnAutoresizingMask;
    [table addTableColumn:column];
    table.columnAutoresizingStyle = NSTableViewLastColumnOnlyAutoresizingStyle;
    table.dataSource = self;
    table.delegate = self;
    table.target = self;
    table.action = @selector(choose:);
    scroll.documentView = table;
    [v addSubview:scroll];
    empty = label(@"", NSMakeRect(18, 160, 356, 84), 14, NSFontWeightRegular);
    empty.maximumNumberOfLines = 3;
    empty.lineBreakMode = NSLineBreakByWordWrapping;
    empty.alignment = NSTextAlignmentCenter;
    empty.textColor = NSColor.secondaryLabelColor;
    [v addSubview:empty];
    hint = label(@"", NSMakeRect(16, 10, 360, 19), 12, NSFontWeightRegular);
    hint.textColor = NSColor.secondaryLabelColor;
    [v addSubview:hint];
}
- (void)poll {
    if (!store || alertOpen)
        return;
    NSPasteboard *pb = NSPasteboard.generalPasteboard;
    NSInteger stamp = pb.changeCount;
    if (historyOpen)
        [self updateHint];
    if (stamp == last)
        return;
    last = stamp;
    BOOL refresh = now != nil;
    now = nil;
    if (!paused && !privateType(pb)) {
        BOOL image = NO;
        NSData *bytes = readCopy(pb, &image);
        if (bytes.length && pb.changeCount == stamp) {
            if (pc_put(store, image, bytes.bytes, bytes.length)) {
                refresh = YES;
                [thumbs removeAllObjects];
            }
        }
    }
    if (refresh && historyOpen)
        [self reload];
}
- (void)updateHint {
    switch (pc_status(store)) {
    case 1:
        hint.stringValue = @"Memory only · Check Keychain and restart the app";
        break;
    case 2:
        hint.stringValue = @"History error · Check disk space and saved data";
        break;
    default:
        hint.stringValue = paused          ? @"Capture paused · Resume from the ••• menu"
                           : installFailed ? @"Shortcut in use · Choose another in the ••• menu"
                           : now           ? @"Select Now to save this text to your history"
                                           : @"↑ ↓  Browse       ↩  Copy       ⌘V  Paste in your app";
    }
}
- (void)reload {
    NSString *q = search.stringValue;
    NSMutableArray *matches = [NSMutableArray array];
    if (now && !q.length)
        [matches addObject:@(-1)];
    NSUInteger count = pc_count(store);
    for (NSUInteger i = 0; i < count; i++) {
        if (q.length) {
            @autoreleasepool {
                size_t length = 0;
                const void *text = pc_text(store, i, &length);
                NSString *value = text ? [[NSString alloc] initWithBytes:text length:length
                                                               encoding:NSUTF8StringEncoding]
                                       : @"Image PNG";
                if (![value localizedCaseInsensitiveContainsString:q])
                    continue;
            }
        }
        [matches addObject:@(i)];
    }
    index = matches.copy;
    clearButton.enabled = count > 0;
    total.stringValue = q.length
        ? [NSString stringWithFormat:@"%lu of %lu saved", (unsigned long)index.count, (unsigned long)count]
        : [NSString stringWithFormat:@"%lu saved", (unsigned long)count];
    total.toolTip = total.stringValue;
    [self updateHint];
    empty.hidden = index.count > 0;
    empty.stringValue = q.length ? @"No matching copies"
                        : paused ? @"Capture is paused"
                                 : @"Your clipboard is ready\nCopy text or an image to get started.";
    [table reloadData];
    if (index.count) {
        [table selectRowIndexes:[NSIndexSet indexSetWithIndex:0] byExtendingSelection:NO];
        [table scrollRowToVisible:0];
    }
}
- (void)controlTextDidChange:(NSNotification *)n {
    [self reload];
}
- (NSInteger)numberOfRowsInTableView:(NSTableView *)tv {
    return index.count;
}
- (NSView *)tableView:(NSTableView *)tv viewForTableColumn:(NSTableColumn *)col row:(NSInteger)row {
    if (row < 0 || (NSUInteger)row >= index.count)
        return nil;
    NSInteger i = index[row].integerValue;
    BOOL image = NO;
    size_t textLength = 0;
    const void *text = i < 0 ? NULL : pc_text(store, i, &textLength);
    NSTableCellView *cell = [[NSTableCellView alloc] initWithFrame:NSMakeRect(0, 0, col.width, 61)];
    if (i >= 0 && !text) {
        // All mutations invalidate the cache. Searching never requests a full PNG.
        NSNumber *key = @(i);
        NSArray *cached = [thumbs objectForKey:key];
        if (!cached) {
            NSString *info = nil;
            NSData *bytes = atIndex(store, i, &image);
            NSImage *pic = bytes ? thumbnail(bytes, &info) : nil;
            if (pic) {
                cached = @[ pic, info ];
                [thumbs setObject:cached forKey:key];
            }
        }
        NSImageView *view =
            [NSImageView imageViewWithImage:cached ? cached[0] : symbol(@"photo", @"Image")];
        view.frame = NSMakeRect(10, 4, 78, 53);
        view.imageScaling = NSImageScaleProportionallyUpOrDown;
        [cell addSubview:view];
        [cell addSubview:label(@"Image", NSMakeRect(101, 30, 190, 20), 14, NSFontWeightMedium)];
        [cell addSubview:label(cached ? cached[1] : @"PNG", NSMakeRect(101, 10, 190, 17), 12,
                               NSFontWeightRegular)];
    } else {
        NSString *s = i < 0 ? [[NSString alloc] initWithData:now encoding:NSUTF8StringEncoding]
                            : [[NSString alloc] initWithBytes:text length:textLength encoding:NSUTF8StringEncoding];
        if (s.length > 500)
            s = [s substringToIndex:[s rangeOfComposedCharacterSequenceAtIndex:499].location];
        NSString *preview = [[s componentsSeparatedByCharactersInSet:NSCharacterSet.newlineCharacterSet]
            componentsJoinedByString:@"  "];
        if (![preview stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceCharacterSet].length)
            preview = @"Whitespace";
        NSTextField *f = label(preview, NSMakeRect(13, 9, col.width - 96, 42), 14, NSFontWeightRegular);
        f.maximumNumberOfLines = 2;
        f.cell.wraps = YES;
        f.lineBreakMode = NSLineBreakByWordWrapping;
        if ([f.cell cellSizeForBounds:f.bounds].height <= 23)
            f.frame = NSMakeRect(13, 19, col.width - 96, 22);
        f.autoresizingMask = NSViewWidthSizable;
        [cell addSubview:f];
    }
    NSString *marker = i < 0 ? @"Now" : [NSString stringWithFormat:@"%ld", (long)i + 1];
    NSTextField *number = label(marker, NSMakeRect(col.width - 78, 22, 62, 17), 12, NSFontWeightMedium);
    number.alignment = NSTextAlignmentRight;
    number.textColor = NSColor.secondaryLabelColor;
    number.autoresizingMask = NSViewMinXMargin;
    [cell addSubview:number];
    return cell;
}
- (void)toggle:(id)sender {
    if (alertOpen || showMenu)
        return;
    if (sender == status.button) {
        NSEventType type = NSApp.currentEvent.type;
        if (type == NSEventTypeRightMouseUp) {
            [self menu:sender];
            return;
        }
        // The left press owns this gesture, even if the button also sends a release.
        if (type == NSEventTypeLeftMouseUp || type == NSEventTypeRightMouseDown)
            return;
    }
    [self changePanel:PCToggle explicit:YES];
}
- (void)changePanel:(PCPanelRequest)request explicit:(BOOL)explicit {
    if (!store)
        return;
    switch (pcChangePanel(&historyOpen, request, alertOpen || (showMenu && request != PCShow))) {
    case PCOpenPanel:
        [self presentHistory:explicit];
        break;
    case PCClosePanel:
        [self dismissHistory:request != PCOutside];
        break;
    case PCNoChange:
        break;
    }
}
- (void)presentHistory:(BOOL)explicit {
    [self poll];
    now = nil;
    if (explicit && !paused) {
        NSPasteboard *pb = NSPasteboard.generalPasteboard;
        NSInteger stamp = pb.changeCount;
        if (privateType(pb)) {
            NSData *data =
                [[pb stringForType:NSPasteboardTypeString] dataUsingEncoding:NSUTF8StringEncoding];
            if (data.length && data.length <= 2 * MiB && stamp == pb.changeCount) {
                size_t length = 0;
                const void *first = pc_text(store, 0, &length);
                if (!first || length != data.length || memcmp(first, data.bytes, length) != 0) {
                    now = data;
                    nowChange = stamp;
                }
            }
        }
    }
    NSRunningApplication *app = NSWorkspace.sharedWorkspace.frontmostApplication;
    if (app.processIdentifier != NSProcessInfo.processInfo.processIdentifier)
        previous = app;
    NSWindow *anchor = status.button.window;
    NSScreen *screen = anchor.screen ?: NSScreen.mainScreen;
    NSRect space = screen.visibleFrame;
    CGFloat left = anchor ? NSMidX(anchor.frame) - panel.frame.size.width / 2 : NSMidX(space) - 196;
    left = MAX(NSMinX(space) + 6, MIN(left, NSMaxX(space) - panel.frame.size.width - 6));
    [panel setFrameTopLeftPoint:NSMakePoint(left, NSMaxY(space) - 5)];
    search.stringValue = @"";
    [self reload];
    [NSApp activateIgnoringOtherApps:YES];
    [panel makeKeyAndOrderFront:nil];
    [panel makeFirstResponder:search];
}
- (void)dismissHistory:(BOOL)restore {
    NSRunningApplication *app = previous;
    previous = nil;
    [panel orderOut:nil];
    now = nil;
    search.stringValue = @"";
    index = @[];
    [table reloadData];
    if (restore && app && !app.terminated)
        [app activateWithOptions:NSApplicationActivateIgnoringOtherApps];
}
// A status item can take key focus before its action runs. Do not dismiss on
// windowDidResignKey. Only clicks outside our UI and real app switches dismiss.
- (BOOL)overStatusItem:(NSPoint)point {
    NSWindow *anchor = status.button.window;
    return anchor && NSPointInRect(point, anchor.frame);
}
- (void)handleLocalClick:(NSEvent *)event {
    if (!historyOpen || event.window == panel || event.window == status.button.window)
        return;
    NSPoint point = event.window ? [event.window convertPointToScreen:event.locationInWindow]
                                 : event.locationInWindow;
    if (![self overStatusItem:point])
        [self changePanel:PCOutside explicit:NO];
}
- (void)applicationDidResignActive:(NSNotification *)notification {
    if (!historyOpen)
        return;
    if ([self overStatusItem:NSEvent.mouseLocation])
        return;
    [self changePanel:PCOutside explicit:NO];
}
- (void)otherAppActivated:(NSNotification *)notification {
    if (!historyOpen || NSApp.isActive)
        return;
    NSRunningApplication *app = notification.userInfo[NSWorkspaceApplicationKey];
    if (app && app.processIdentifier != NSProcessInfo.processInfo.processIdentifier &&
        [app isEqual:NSWorkspace.sharedWorkspace.frontmostApplication])
        [self changePanel:PCOutside explicit:NO];
}
- (void)applicationDidHide:(NSNotification *)notification {
    [self changePanel:PCOutside explicit:NO];
}
- (void)choose:(id)sender {
    NSInteger row = sender == table ? table.clickedRow : table.selectedRow;
    if (row < 0 || (NSUInteger)row >= index.count)
        return;
    NSInteger i = index[row].integerValue;
    NSPasteboard *pb = NSPasteboard.generalPasteboard;
    BOOL image = NO;
    NSData *data = i < 0 ? now : atIndex(store, i, &image);
    if (i < 0 && (!now || pb.changeCount != nowChange)) {
        now = nil;
        [self reload];
        NSBeep();
        return;
    }
    if (!data.length)
        return;
    NSData *copy = data;
    if (i >= 0) {
        NSPasteboardItem *item = [NSPasteboardItem new];
        BOOL ok = image ? [item setData:copy forType:NSPasteboardTypePNG]
                        : [item setString:[[NSString alloc] initWithData:copy encoding:NSUTF8StringEncoding]
                                  forType:NSPasteboardTypeString];
        if (!ok) {
            NSBeep();
            return;
        }
        [pb clearContents];
        if (![pb writeObjects:@[ item ]]) {
            NSBeep();
            return;
        }
        last = pb.changeCount;
    }
    if (pc_put(store, image, copy.bytes, copy.length))
        [thumbs removeAllObjects];
    [self changePanel:PCHide explicit:YES];
}
- (BOOL)handleKey:(NSEvent *)event {
    if (!panel.isKeyWindow || event.window != panel || alertOpen || showMenu)
        return NO;
    NSUInteger flags = event.modifierFlags & NSEventModifierFlagDeviceIndependentFlagsMask;
    if ([search.currentEditor isKindOfClass:NSTextView.class] &&
        [(NSTextView *)search.currentEditor hasMarkedText])
        return NO;
    if (event.keyCode == kVK_Escape) {
        if (search.stringValue.length) {
            search.stringValue = @"";
            [self reload];
            [panel makeFirstResponder:search];
        } else {
            [self changePanel:PCHide explicit:YES];
        }
        return YES;
    }
    if (event.keyCode == kVK_Return || event.keyCode == kVK_ANSI_KeypadEnter) {
        [self choose:nil];
        return YES;
    }
    if (event.keyCode == kVK_DownArrow || event.keyCode == kVK_UpArrow) {
        if (index.count) {
            NSInteger row = table.selectedRow + (event.keyCode == kVK_DownArrow ? 1 : -1);
            row = MIN((NSInteger)index.count - 1, MAX(0, row));
            [table selectRowIndexes:[NSIndexSet indexSetWithIndex:row] byExtendingSelection:NO];
            [table scrollRowToVisible:row];
        }
        return YES;
    }
    if ((flags & NSEventModifierFlagCommand) && event.keyCode == kVK_ANSI_Q) {
        [NSApp terminate:nil];
        return YES;
    }
    if ((flags & NSEventModifierFlagCommand) && event.keyCode == kVK_Delete) {
        NSInteger row = table.selectedRow;
        if (row >= 0 && (NSUInteger)row < index.count && index[row].integerValue >= 0) {
            pc_delete(store, index[row].unsignedIntegerValue);
            [thumbs removeAllObjects];
            [self reload];
        }
        return YES;
    }
    if ((flags & NSEventModifierFlagCommand) && event.keyCode == kVK_ANSI_F) {
        [panel makeFirstResponder:search];
        [search selectText:nil];
        return YES;
    }
    // A menu-bar app has no Edit menu. Route editing shortcuts to the field editor.
    if ((flags & NSEventModifierFlagCommand) && [panel.firstResponder isKindOfClass:NSTextView.class]) {
        NSTextView *editor = (NSTextView *)panel.firstResponder;
        switch (event.keyCode) {
        case kVK_ANSI_A:
            [editor selectAll:nil];
            return YES;
        case kVK_ANSI_V:
            [editor pasteAsPlainText:nil];
            return YES;
        case kVK_ANSI_C:
            [editor copy:nil];
            return YES;
        case kVK_ANSI_X:
            [editor cut:nil];
            return YES;
        }
    }
    return NO;
}
- (NSMenuItem *)add:(NSString *)name action:(SEL)sel menu:(NSMenu *)m {
    NSMenuItem *entry = [m addItemWithTitle:name action:sel keyEquivalent:@""];
    entry.target = self;
    return entry;
}
- (NSString *)installedVersion {
    return [NSBundle.mainBundle objectForInfoDictionaryKey:@"CFBundleShortVersionString"];
}
- (void)viewUpdate:(id)sender {
    if (!pcNewer(availableVersion, self.installedVersion))
        return;
    NSString *address = [NSString stringWithFormat:
        @"https://github.com/Sentinel95/PrivateClipboard/tree/main/downloads/macos/%@", availableVersion];
    [NSWorkspace.sharedWorkspace openURL:[NSURL URLWithString:address]];
}
- (void)showUpdateResult:(NSString *)version {
    if (alertOpen || showMenu)
        return;
    alertOpen = YES;
    NSAlert *alert = [NSAlert new];
    if (!version) {
        alert.messageText = @"Couldn’t check for updates";
        alert.informativeText = @"Check your internet connection and try again later.";
    } else if (availableVersion) {
        alert.messageText = [NSString stringWithFormat:@"Private Clipboard %@ is available", version];
        alert.informativeText = @"View the Mac download on GitHub. You choose when to install it.";
        [alert addButtonWithTitle:@"View on GitHub"];
        [alert addButtonWithTitle:@"Later"].keyEquivalent = @"\033";
    } else {
        alert.messageText = @"Private Clipboard is up to date";
        alert.informativeText = [@"Installed version " stringByAppendingString:self.installedVersion];
    }
    [NSApp activateIgnoringOtherApps:YES];
    NSModalResponse result = [alert runModal];
    alertOpen = NO;
    if (version && availableVersion && result == NSAlertFirstButtonReturn)
        [self viewUpdate:nil];
    else if (historyOpen)
        [panel makeKeyAndOrderFront:nil];
}
- (void)checkUpdates:(id)sender {
    NSUserDefaults *prefs = NSUserDefaults.standardUserDefaults;
    BOOL manual = sender != nil;
    double nowTime = NSDate.date.timeIntervalSince1970;
    if (checkTask || (!manual && !pcDue([prefs boolForKey:@"DailyUpdateChecks"],
                                        [prefs doubleForKey:@"LastUpdateCheck"], nowTime)))
        return;
    [prefs setDouble:nowTime forKey:@"LastUpdateCheck"];
    NSURL *url = [NSURL URLWithString:
        @"https://raw.githubusercontent.com/Sentinel95/PrivateClipboard/main/downloads/macos/latest.json"];
    NSURLSessionConfiguration *configuration = NSURLSessionConfiguration.ephemeralSessionConfiguration;
    configuration.timeoutIntervalForResource = 15;
    configuration.HTTPCookieStorage = nil;
    configuration.URLCredentialStorage = nil;
    NSURLSession *session = [NSURLSession sessionWithConfiguration:configuration];
    checkTask = [session dataTaskWithURL:url completionHandler:^(NSData *data, NSURLResponse *reply, NSError *error) {
        NSString *version = !error && [reply isKindOfClass:NSHTTPURLResponse.class] &&
            ((NSHTTPURLResponse *)reply).statusCode == 200 && [url isEqual:reply.URL] ? pcMacVersion(data) : nil;
        dispatch_async(dispatch_get_main_queue(), ^{
            self->checkTask = nil;
            if (version) {
                self->availableVersion = pcNewer(version, self.installedVersion) ? version : nil;
                self->status.button.toolTip = self->availableVersion ?
                    [NSString stringWithFormat:@"Private Clipboard %@ available", version] : title;
                [self setIcon];
            }
            if (manual)
                [self showUpdateResult:version];
        });
    }];
    [checkTask resume];
    [session finishTasksAndInvalidate];
}
- (void)scheduleUpdates {
    [updateTimer invalidate];
    updateTimer = nil;
    if (![NSUserDefaults.standardUserDefaults boolForKey:@"DailyUpdateChecks"])
        return;
    [self checkUpdates:nil];
    __weak Controller *weak = self;
    updateTimer = [NSTimer scheduledTimerWithTimeInterval:3600 repeats:YES block:^(NSTimer *t) {
        [weak checkUpdates:nil];
    }];
}
- (void)toggleUpdates:(id)sender {
    NSUserDefaults *prefs = NSUserDefaults.standardUserDefaults;
    [prefs setBool:![prefs boolForKey:@"DailyUpdateChecks"] forKey:@"DailyUpdateChecks"];
    [self scheduleUpdates];
}
- (void)menu:(NSButton *)sender {
    NSMenu *m = [NSMenu new];
    m.autoenablesItems = NO;
    if (!historyOpen)
        [self add:@"Show History" action:@selector(showHistory:) menu:m];
    [self add:paused ? @"Resume Capture" : @"Pause Capture" action:@selector(pause:) menu:m];
    NSMenuItem *li = [self add:login.status == 2 ? @"Approve in Login Items…" : @"Open at Login"
                        action:@selector(setLogin:)
                          menu:m];
    li.enabled = login != nil;
    li.state = login.status == 1;
    [m addItem:NSMenuItem.separatorItem];
    NSArray *names =
        @[ @"⌥⌘V    Option + Command + V", @"⌃⌥V    Control + Option + V", @"No Keyboard Shortcut" ];
    for (NSInteger i = 0; i < 3; i++) {
        NSMenuItem *entry = [self add:names[i] action:@selector(setComboItem:) menu:m];
        entry.tag = i;
        entry.state = combo == i;
    }
    [m addItem:NSMenuItem.separatorItem];
    [self add:[@"Version " stringByAppendingString:self.installedVersion] action:NULL menu:m].enabled = NO;
    if (availableVersion)
        [self add:[NSString stringWithFormat:@"View Update %@…", availableVersion]
            action:@selector(viewUpdate:) menu:m];
    [self add:checkTask ? @"Checking for Updates…" : @"Check for Updates…"
        action:@selector(checkUpdates:) menu:m].enabled = checkTask == nil;
    [self add:@"Check Daily for Updates" action:@selector(toggleUpdates:) menu:m].state =
        [NSUserDefaults.standardUserDefaults boolForKey:@"DailyUpdateChecks"];
    [m addItem:NSMenuItem.separatorItem];
    [self add:@"Quit Private Clipboard" action:@selector(quit:) menu:m];
    showMenu = YES;
    [m popUpMenuPositioningItem:nil
                     atLocation:NSMakePoint(0, sender.isFlipped ? NSMaxY(sender.bounds) : 0)
                         inView:sender];
    showMenu = NO;
    if (historyOpen)
        [panel makeKeyAndOrderFront:nil];
}
- (void)showHistory:(id)sender {
    [self changePanel:PCShow explicit:YES];
}
- (void)pause:(id)sender {
    paused = !paused;
    [NSUserDefaults.standardUserDefaults setBool:paused forKey:@"Paused"];
    last = NSPasteboard.generalPasteboard.changeCount;
    now = nil;
    [self setIcon];
    [self reload];
}
- (void)setComboItem:(NSMenuItem *)item {
    combo = item.tag;
    [NSUserDefaults.standardUserDefaults setInteger:combo forKey:@"Shortcut"];
    [self bindShortcut];
    [self updateHint];
}
- (void)setLogin:(id)sender {
    NSError *err = nil;
    if (login.status == 2) {
        [NSWorkspace.sharedWorkspace
            openURL:
                [NSURL URLWithString:@"x-apple.systempreferences:com.apple.LoginItems-Settings.extension"]];
        return;
    }
    BOOL ok =
        login.status == 1 ? [login unregisterAndReturnError:&err] : [login registerAndReturnError:&err];
    if (!ok || login.status == 2) {
        NSAlert *alert = [NSAlert new];
        alert.messageText = @"Check Login Items";
        alert.informativeText = err.localizedDescription
                                    ?: @"Move the app into Applications and approve it in System Settings "
                                       @"→ General → Login Items.";
        alert.window.level = NSModalPanelWindowLevel;
        [alert runModal];
    }
}
- (void)clear:(id)sender {
    if (alertOpen || !pc_count(store))
        return;
    alertOpen = YES;
    NSAlert *alert = [NSAlert new];
    alert.messageText = @"Clear all saved text and images?";
    alert.informativeText = pc_status(store) == 1
        ? @"This clears the current session, including hidden results. Saved files and the Mac clipboard stay unchanged."
        : @"This also deletes items hidden by your search. It cannot be undone. "
          @"Your current Mac clipboard will stay unchanged.";
    NSButton *cancel = [alert addButtonWithTitle:@"Cancel"];
    [alert addButtonWithTitle:@"Clear History"];
    cancel.keyEquivalent = @"\r";
    alert.window.level = NSModalPanelWindowLevel;
    if ([alert runModal] == NSAlertSecondButtonReturn) {
        if (pc_clear(store)) {
            now = nil;
            search.stringValue = @"";
            [thumbs removeAllObjects];
            [self reload];
        } else {
            NSBeep();
            [self updateHint];
        }
    }
    alertOpen = NO;
    [panel makeKeyAndOrderFront:nil];
    [panel makeFirstResponder:search];
    // A new copy made while the dialog was up belongs to the next capture.
    [self poll];
}
- (void)quit:(id)sender {
    dispatch_async(dispatch_get_main_queue(), ^{
      [NSApp terminate:nil];
    });
}
@end
int main(void) {
    @autoreleasepool {
        NSApplication *app = NSApplication.sharedApplication;
        [app setActivationPolicy:NSApplicationActivationPolicyAccessory];
        __attribute__((objc_precise_lifetime)) Controller *owner = [Controller new];
        app.delegate = owner;
        [app run];
    }
    return 0;
}
