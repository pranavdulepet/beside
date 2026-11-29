// On a Mac with Screen Recording enabled for the terminal:
// clang -fobjc-arc tests/guidance-sheet.m -framework AppKit -framework Vision -framework ScreenCaptureKit -framework QuartzCore -framework ApplicationServices -o /tmp/beside-sheet-test && /tmp/beside-sheet-test
#import "../src-tauri/overlay.m"

BOOL beside_guidance_session(void) { return YES; }
BOOL beside_overlay_allowed(const char *raw, NSString *bundle) { return YES; }

static NSTextField *addLabel(NSWindow *window, NSString *title, CGFloat y) {
    NSTextField *label = [NSTextField labelWithString:title];
    label.font = [NSFont systemFontOfSize:20];
    [label sizeToFit];
    [label setFrameOrigin:NSMakePoint(30, y)];
    [window.contentView addSubview:label];
    return label;
}

static CGRect screenBounds(NSWindow *window, NSView *view) {
    NSRect bounds = [window convertRectToScreen:[view convertRect:view.bounds toView:nil]];
    bounds.origin.y = NSMaxY(NSScreen.screens.firstObject.frame) - NSMaxY(bounds);
    return bounds;
}

int main(void) {
    @autoreleasepool {
        NSApplication *app = NSApplication.sharedApplication;
        [app setActivationPolicy:NSApplicationActivationPolicyAccessory];
        [app finishLaunching];
        NSWindow *(^makeWindow)(CGFloat, CGFloat) = ^NSWindow *(CGFloat w, CGFloat h) {
            return [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, w, h)
                  styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
        };
        NSWindow *document = makeWindow(720, 520);
        [document center];
        addLabel(document, @"Document footer", 20);
        NSWindow *sheet = makeWindow(340, 180);
        NSTextField *first = addLabel(sheet, @"First option", 105);
        NSTextField *second = addLabel(sheet, @"Second option", 52);
        [document makeKeyAndOrderFront:nil];
        [document beginSheet:sheet completionHandler:nil];
        [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.7]];

        CGWindowID wid = (CGWindowID)sheet.windowNumber;
        NSArray *info = CFBridgingRelease(CGWindowListCopyWindowInfo(kCGWindowListOptionIncludingWindow, wid));
        CGRect frame;
        NSCAssert(info.count && CGRectMakeWithDictionaryRepresentation(
            (__bridge CFDictionaryRef)info.firstObject[(id)kCGWindowBounds], &frame), @"Missing sheet frame");
        NSMutableArray *elements = [NSMutableArray array];
        NSString *image = collect_vision_elements(wid, NSProcessInfo.processInfo.processIdentifier, frame, elements);
        NSCAssert(image.length, @"The test terminal needs Screen Recording access");
        for (NSTextField *label in @[first, second]) {
            NSDictionary *match = [elements filteredArrayUsingPredicate:
                [NSPredicate predicateWithFormat:@"label == %@", label.stringValue]].firstObject;
            NSCAssert(match, @"Missing %@", label.stringValue);
            CGPoint center = CGPointMake([match[@"x"] doubleValue] + [match[@"w"] doubleValue] / 2,
                                         [match[@"y"] doubleValue] + [match[@"h"] doubleValue] / 2);
            NSCAssert(CGRectContainsPoint(screenBounds(sheet, label), center), @"Pointer misses %@", label.stringValue);
        }
        NSCAssert(![[elements valueForKey:@"label"] containsObject:@"Document footer"], @"Captured the parent document");
        [document endSheet:sheet];
        [document orderOut:nil];
        puts("Both pointers land inside their sheet labels. The parent document is absent.");
    }
    return 0;
}
