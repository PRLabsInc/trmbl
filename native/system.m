#import <AppKit/AppKit.h>
#import <Security/Security.h>
#import <dlfcn.h>
#import <sandbox.h>
#import <IOKit/IOKitLib.h>

int oh_bundle_info(const char *path, char *name, size_t name_len, char *bundle_id, size_t id_len) {
    @autoreleasepool {
        NSString *p = [NSFileManager.defaultManager stringWithFileSystemRepresentation:path length:strlen(path)];
        NSBundle *bundle = [NSBundle bundleWithPath:p];
        if (!bundle) return 0;
        NSString *title = [NSFileManager.defaultManager displayNameAtPath:p];
        if ([title hasSuffix:@".app"]) title = title.stringByDeletingPathExtension;
        strlcpy(name, title.UTF8String ?: "", name_len);
        strlcpy(bundle_id, bundle.bundleIdentifier.UTF8String ?: "", id_len);
        return 1;
    }
}

int oh_write_icon(const char *path, const char *out, int size) {
    @autoreleasepool {
        NSString *p = [NSFileManager.defaultManager stringWithFileSystemRepresentation:path length:strlen(path)];
        NSImage *icon = [NSWorkspace.sharedWorkspace iconForFile:p];
        if (!icon) return 0;
        NSBitmapImageRep *rep = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
            pixelsWide:size pixelsHigh:size bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO
            colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:0 bitsPerPixel:0];
        [NSGraphicsContext saveGraphicsState];
        NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithBitmapImageRep:rep];
        [icon drawInRect:NSMakeRect(0, 0, size, size) fromRect:NSZeroRect operation:NSCompositingOperationCopy fraction:1];
        [NSGraphicsContext restoreGraphicsState];
        NSData *png = [rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
        NSString *o = [NSFileManager.defaultManager stringWithFileSystemRepresentation:out length:strlen(out)];
        return [png writeToFile:o atomically:YES] ? 1 : 0;
    }
}

int oh_responsible_pid(int pid) {
    static int (*lookup)(int);
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        lookup = dlsym(RTLD_DEFAULT, "responsibility_get_pid_responsible_for_pid");
    });
    return lookup ? lookup(pid) : -1;
}

int oh_seal(const char *profile) {
    char *error = NULL;
    int result = sandbox_init(profile, 0, &error);
    if (error) sandbox_free_error(error);
    return result;
}

static void copy_registry(CFStringRef key, char *out, size_t len) {
    io_service_t service = IOServiceGetMatchingService(kIOMainPortDefault, IOServiceMatching("IOPlatformExpertDevice"));
    if (!service) return;
    CFTypeRef value = IORegistryEntryCreateCFProperty(service, key, kCFAllocatorDefault, 0);
    IOObjectRelease(service);
    if (!value) return;
    if (CFGetTypeID(value) == CFStringGetTypeID()) {
        CFStringGetCString(value, out, len, kCFStringEncodingUTF8);
    }
    CFRelease(value);
}

void oh_device_ids(char *uuid, size_t uuid_len, char *serial, size_t serial_len) {
    uuid[0] = 0;
    serial[0] = 0;
    copy_registry(CFSTR(kIOPlatformUUIDKey), uuid, uuid_len);
    copy_registry(CFSTR(kIOPlatformSerialNumberKey), serial, serial_len);
}

void oh_bar_place(void);

int oh_claim_app(void) {
    @autoreleasepool {
        oh_bar_place();
        Class wanted = NSClassFromString(@"GPUIApplication");
        if (!wanted) return 0;
        return [[wanted sharedApplication] isKindOfClass:wanted] ? 1 : 0;
    }
}

void oh_alert(const char *title, const char *text) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
        NSAlert *alert = [NSAlert new];
        alert.messageText = [NSString stringWithUTF8String:title];
        alert.informativeText = [NSString stringWithUTF8String:text];
        [NSApp activateIgnoringOtherApps:YES];
        [alert runModal];
    }
}

int oh_signing(const char *path, char *who, size_t len) {
    @autoreleasepool {
        who[0] = 0;
        NSString *p = [NSFileManager.defaultManager stringWithFileSystemRepresentation:path length:strlen(path)];
        SecStaticCodeRef code = NULL;
        if (SecStaticCodeCreateWithPath((__bridge CFURLRef)[NSURL fileURLWithPath:p], kSecCSDefaultFlags, &code) != errSecSuccess) return 0;
        CFDictionaryRef raw = NULL;
        OSStatus status = SecCodeCopySigningInformation(code, kSecCSSigningInformation, &raw);
        CFRelease(code);
        if (status != errSecSuccess || !raw) return 0;
        NSDictionary *info = CFBridgingRelease(raw);
        if (!info[(__bridge id)kSecCodeInfoIdentifier]) return 1;
        uint32_t flags = [info[(__bridge id)kSecCodeInfoFlags] unsignedIntValue];
        if (flags & kSecCodeSignatureAdhoc) return 2;
        NSArray *chain = info[(__bridge id)kSecCodeInfoCertificates];
        NSString *leaf = nil;
        if (chain.count) {
            CFStringRef name = NULL;
            if (SecCertificateCopyCommonName((__bridge SecCertificateRef)chain[0], &name) == errSecSuccess && name) leaf = CFBridgingRelease(name);
        }
        if ([leaf isEqual:@"Software Signing"] || info[(__bridge id)kSecCodeInfoPlatformIdentifier]) return 3;
        NSString *team = info[(__bridge id)kSecCodeInfoTeamIdentifier];
        NSString *shown = leaf;
        NSRange colon = [leaf rangeOfString:@": "];
        if (colon.location != NSNotFound) shown = [leaf substringFromIndex:NSMaxRange(colon)];
        if ([leaf hasPrefix:@"Apple Mac OS Application Signing"]) shown = [NSString stringWithFormat:@"the App Store (%@)", team ?: @""];
        strlcpy(who, (shown ?: team ?: @"").UTF8String, len);
        return who[0] ? 4 : 2;
    }
}

int oh_ask_to_quit(const char *bundle_id) {
    @autoreleasepool {
        int asked = 0;
        for (NSRunningApplication *a in [NSRunningApplication runningApplicationsWithBundleIdentifier:@(bundle_id)]) {
            asked += [a terminate] ? 1 : 0;
        }
        return asked;
    }
}

int oh_is_running(const char *bundle_id) {
    @autoreleasepool {
        return (int)[NSRunningApplication runningApplicationsWithBundleIdentifier:@(bundle_id)].count;
    }
}

int oh_reduce_motion(void) {
    return NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion ? 1 : 0;
}
