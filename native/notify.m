#import <Foundation/Foundation.h>
#import <UserNotifications/UserNotifications.h>

typedef void (*oh_notify_callback)(int action);

@interface OhNotifyDelegate : NSObject <UNUserNotificationCenterDelegate>
@property(nonatomic) oh_notify_callback callback;
@end

@implementation OhNotifyDelegate
- (void)userNotificationCenter:(UNUserNotificationCenter *)center
       willPresentNotification:(UNNotification *)notification
         withCompletionHandler:(void (^)(UNNotificationPresentationOptions))completionHandler {
    completionHandler(UNNotificationPresentationOptionBanner | UNNotificationPresentationOptionList | UNNotificationPresentationOptionSound);
}

- (void)userNotificationCenter:(UNUserNotificationCenter *)center
    didReceiveNotificationResponse:(UNNotificationResponse *)response
             withCompletionHandler:(void (^)(void))completionHandler {
    if (self.callback) self.callback(1);
    completionHandler();
}
@end

static OhNotifyDelegate *oh_notify_delegate;

static int oh_notify_usable(void) {
    return [[NSBundle mainBundle] bundleIdentifier] != nil && [[[NSBundle mainBundle] bundlePath] hasSuffix:@".app"];
}

int oh_notify_start(oh_notify_callback callback) {
    @autoreleasepool {
        if (!oh_notify_usable()) return 0;
        oh_notify_delegate = [OhNotifyDelegate new];
        oh_notify_delegate.callback = callback;
        [UNUserNotificationCenter currentNotificationCenter].delegate = oh_notify_delegate;
        return 1;
    }
}

int oh_notify_state(void) {
    @autoreleasepool {
        if (!oh_notify_usable()) return -1;
        __block int state = -1;
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        [[UNUserNotificationCenter currentNotificationCenter] getNotificationSettingsWithCompletionHandler:^(UNNotificationSettings *s) {
            switch (s.authorizationStatus) {
                case UNAuthorizationStatusNotDetermined: state = 0; break;
                case UNAuthorizationStatusDenied: state = 2; break;
                default: state = 1; break;
            }
            dispatch_semaphore_signal(done);
        }];
        dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC));
        return state;
    }
}

void oh_notify(const char *ident, const char *title, const char *body) {
    @autoreleasepool {
        if (!oh_notify_usable()) return;
        NSString *i = [NSString stringWithUTF8String:ident];
        NSString *t = [NSString stringWithUTF8String:title];
        NSString *b = [NSString stringWithUTF8String:body];
        UNUserNotificationCenter *center = [UNUserNotificationCenter currentNotificationCenter];
        [center requestAuthorizationWithOptions:(UNAuthorizationOptionAlert | UNAuthorizationOptionSound)
                              completionHandler:^(BOOL granted, __unused NSError *error) {
            if (!granted) return;
            UNMutableNotificationContent *content = [UNMutableNotificationContent new];
            content.title = t;
            content.body = b;
            content.sound = [UNNotificationSound defaultSound];
            content.threadIdentifier = @"trmbl";
            UNNotificationRequest *request = [UNNotificationRequest requestWithIdentifier:i content:content trigger:nil];
            [center addNotificationRequest:request withCompletionHandler:nil];
        }];
    }
}
