// AppKit owns file selection and persistent access. SDL remains the
// application delegate and delivers Finder opens and drops as drop events.
#import <AppKit/AppKit.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>

enum { OpenCart = 1, Games, Backups, Migrate, Reset };
static NSString *const collections[] = {nil, nil, @"CartridgeFolders", @"BackupFolders"};
static NSMutableArray<NSURL *> *scopes;
static NSMutableArray<NSArray *> *events;
static NSMenuItem *importItem;

// Only the unsandboxed command-line host searches mounted volumes.
void zeus_volumes(void *context, void (*add)(void *, const char *)) {
    @autoreleasepool {
        NSArray *urls = [NSFileManager.defaultManager
            mountedVolumeURLsIncludingResourceValuesForKeys:@[NSURLVolumeIsRemovableKey]
            options:NSVolumeEnumerationSkipHiddenVolumes];
        for (NSURL *url in urls) {
            NSNumber *removable = nil;
            if ([url getResourceValue:&removable forKey:NSURLVolumeIsRemovableKey error:NULL] &&
                removable.boolValue) add(context, url.fileSystemRepresentation);
        }
    }
}

char *zeus_support(void) {
    @autoreleasepool {
        NSURL *base = [NSFileManager.defaultManager URLsForDirectory:NSApplicationSupportDirectory
                                                           inDomains:NSUserDomainMask].firstObject;
        return base ? strdup(base.fileSystemRepresentation) : NULL;
    }
}

void zeus_notice(const char *message) {
    @autoreleasepool {
        NSAlert *alert = [NSAlert new];
        alert.messageText = @"Zeus 2";
        alert.informativeText = [NSString stringWithUTF8String:message];
        [alert runModal];
    }
}

static NSData *bookmark(NSURL *url, NSInteger action) {
    NSError *error = nil;
    NSURLBookmarkCreationOptions options = NSURLBookmarkCreationWithSecurityScope;
    if (action == Games) options |= NSURLBookmarkCreationSecurityScopeAllowOnlyReadAccess;
    NSData *data = [url bookmarkDataWithOptions:options includingResourceValuesForKeys:nil
                                 relativeToURL:nil error:&error];
    if (!data) zeus_notice(error.localizedDescription.UTF8String ?: "Unable to remember this folder.");
    return data;
}

static void restore(NSInteger action) {
    NSString *key = collections[action];
    NSUserDefaults *prefs = NSUserDefaults.standardUserDefaults;
    NSMutableArray *saved = [NSMutableArray array];
    for (NSData *entry in [prefs arrayForKey:key]) {
        NSData *data = entry;
        if (![data isKindOfClass:NSData.class]) continue;
        BOOL stale = NO;
        NSURL *url = [NSURL URLByResolvingBookmarkData:data
            options:NSURLBookmarkResolutionWithSecurityScope | NSURLBookmarkResolutionWithoutUI |
                    NSURLBookmarkResolutionWithoutMounting
            relativeToURL:nil bookmarkDataIsStale:&stale error:NULL];
        // Keep disconnected media in preferences. Try it again at next launch.
        if (url.isFileURL && [url startAccessingSecurityScopedResource]) {
            [scopes addObject:url];
            if (stale) data = bookmark(url, action) ?: data;
            [events addObject:@[@(action), url]];
        }
        [saved addObject:data];
    }
    [prefs setObject:saved forKey:key];
}

@interface ZeusFiles : NSObject
@end
@implementation ZeusFiles
- (void)choose:(NSMenuItem *)item {
    NSInteger action = item.tag;
    NSUserDefaults *prefs = NSUserDefaults.standardUserDefaults;
    if (action == Reset) {
        for (NSInteger i = Games; i <= Backups; ++i) [prefs removeObjectForKey:collections[i]];
        [events addObject:@[@(Reset), NSNull.null]];
        // An in-flight scan or save may still hold a URL. Balance scopes at shutdown.
        return;
    }
    NSOpenPanel *panel = NSOpenPanel.openPanel;
    panel.canChooseDirectories = action != OpenCart;
    panel.canChooseFiles = action == OpenCart;
    panel.allowsMultipleSelection = action == Games || action == Backups;
    panel.canCreateDirectories = action == Backups;
    if (action == OpenCart) panel.allowedContentTypes = @[[UTType typeWithFilenameExtension:@"zcart"]];
    if (action == Migrate) {
        panel.message = @"Choose your previous Zeus 2 data folder. Zeus will check and copy the library, saves and screenshots, then close. Reopen Zeus to use the copy. Your original files stay where they are.";
        panel.prompt = @"Copy Library";
    }
    if ([panel runModal] != NSModalResponseOK) return;
    for (NSURL *url in panel.URLs) {
        if (action == Games || action == Backups) {
            NSData *data = bookmark(url, action);
            if (!data) continue;
            NSString *key = collections[action];
            NSMutableArray *saved = [[prefs arrayForKey:key] mutableCopy] ?: [NSMutableArray array];
            if (![saved containsObject:data]) [saved addObject:data];
            [prefs setObject:saved forKey:key];
        }
        [events addObject:@[@(action), url]];
    }
}
@end

static ZeusFiles *files;
void zeus_install_menu(void) {
    @autoreleasepool {
        files = [ZeusFiles new];
        scopes = [NSMutableArray array];
        events = [NSMutableArray array];
        NSMenu *menu = [[NSMenu alloc] initWithTitle:@"File"];
        NSArray *names = @[@"Open Cartridge…", @"Add Games Folder…", @"Add Backup Folder…",
                           @"Import Previous Library…", @"Forget Folders"];
        menu.autoenablesItems = NO;
        for (NSInteger i = OpenCart; i <= Reset; ++i) {
            NSMenuItem *choice = [menu addItemWithTitle:names[i-1] action:@selector(choose:)
                                           keyEquivalent:i == OpenCart ? @"o" : @""];
            choice.target = files;
            choice.tag = i;
            if (i == Migrate) importItem = choice;
        }
        NSMenuItem *entry = [NSApp.mainMenu insertItemWithTitle:@"File" action:NULL keyEquivalent:@"" atIndex:1];
        entry.submenu = menu;
        restore(Games);
        restore(Backups);
    }
}

int zeus_next_file(bool allowImport, char **path) {
    @autoreleasepool {
        importItem.enabled = allowImport;
        NSArray *pair = events.firstObject;
        if (!pair) return 0;
        [events removeObjectAtIndex:0];
        int action = [pair[0] intValue];
        if (action != Reset) *path = strdup([(NSURL *)pair[1] fileSystemRepresentation]);
        return action;
    }
}

void zeus_end_access(void) {
    for (NSURL *url in scopes) [url stopAccessingSecurityScopedResource];
    scopes = nil;
}
