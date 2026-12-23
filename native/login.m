#import <AppKit/AppKit.h>
#import <ServiceManagement/ServiceManagement.h>

static int oh_login_usable(void) {
    return [[NSBundle mainBundle] bundleIdentifier] != nil && [[[NSBundle mainBundle] bundlePath] hasSuffix:@".app"];
}

int oh_login_state(void) {
    @autoreleasepool {
        if (!oh_login_usable()) return -1;
        switch (SMAppService.mainAppService.status) {
            case SMAppServiceStatusEnabled:
                return 1;
            case SMAppServiceStatusRequiresApproval:
                return 2;
            default:
                return 0;
        }
    }
}

int oh_login_set(int on) {
    @autoreleasepool {
        if (!oh_login_usable()) return 0;
        NSError *error = nil;
        BOOL done = on ? [SMAppService.mainAppService registerAndReturnError:&error] : [SMAppService.mainAppService unregisterAndReturnError:&error];
        return done ? 1 : 0;
    }
}

int oh_login_launched(void) {
    @autoreleasepool {
        NSAppleEventDescriptor *event = [[NSAppleEventManager sharedAppleEventManager] currentAppleEvent];
        if (event == nil || event.eventID != kAEOpenApplication) return 0;
        return [event paramDescriptorForKeyword:keyAEPropData].enumCodeValue == keyAELaunchedAsLogInItem ? 1 : 0;
    }
}
