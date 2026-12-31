// Linked only into a test build, never into the release binaries.
// Exercise the normal Cocoa -> SDL -> player -> sandboxed cartridge path.
// Post local events to this app only, without global input permissions.
#import <AppKit/AppKit.h>
#include <stdlib.h>

static void send_input(int delay_ms) {
    for (int i = 0; i < 5; ++i) {
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (delay_ms + i * 210) * NSEC_PER_MSEC),
                       dispatch_get_main_queue(), ^{
            NSWindow *window = NSApp.keyWindow;
            if (!window) window = NSApp.mainWindow;
            if (!window || ![window.title isEqualToString:@"Zeus 2"]) return;
            NSPoint at = NSMakePoint(NSMidX(window.contentView.bounds), NSMidY(window.contentView.bounds));
            NSTimeInterval now = NSProcessInfo.processInfo.systemUptime;
            NSEvent *event;
            if (i < 2) {
                event = [NSEvent keyEventWithType:i == 0 ? NSEventTypeKeyDown : NSEventTypeKeyUp
                    location:at modifierFlags:0 timestamp:now windowNumber:window.windowNumber context:nil
                    characters:@"a" charactersIgnoringModifiers:@"a" isARepeat:NO keyCode:0];
            } else {
                NSEventType type = i == 2 ? NSEventTypeMouseMoved :
                                   i == 3 ? NSEventTypeLeftMouseDown : NSEventTypeLeftMouseUp;
                event = [NSEvent mouseEventWithType:type
                    location:at modifierFlags:0 timestamp:now windowNumber:window.windowNumber context:nil
                    eventNumber:i clickCount:1 pressure:i == 3 ? 1.0 : 0.0];
            }
            [NSApp postEvent:event atStart:NO];
        });
    }
}

__attribute__((constructor)) static void local_input_probe(void) {
    if (!getenv("ZEUS_COCOA_INPUT_TEST")) return;
    // Exercise the focused window soon after startup. Repeat for slower
    // device initialization or a window that briefly lost focus.
    send_input(1600);
    send_input(5500);
    if (getenv("ZEUS_FINDER_TEST")) {
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 8 * NSEC_PER_SEC),
                       dispatch_get_main_queue(), ^{
            NSMenu *menu = [NSApp.mainMenu itemWithTitle:@"File"].submenu;
            if ([menu itemWithTitle:@"Open Cartridge…"] && [menu itemWithTitle:@"Add Games Folder…"])
                fprintf(stderr, "Zeus file menu present\n");
            [NSApp terminate:nil];
        });
    }
}
