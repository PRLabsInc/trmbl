#import <CoreAudio/CoreAudio.h>
#import <CoreMediaIO/CMIOHardware.h>
#import <Foundation/Foundation.h>
#import <IOKit/IOKitLib.h>
#import <IOKit/storage/IOBlockStorageDriver.h>
#import <IOKit/storage/IOMedia.h>
#import <IOKit/storage/IOStorageDeviceCharacteristics.h>
#import <SystemConfiguration/SystemConfiguration.h>
#import <mach/mach_time.h>
#import <net/if.h>
#import <net/if_dl.h>
#import <net/route.h>
#import <sys/sysctl.h>

static NSDictionary *hardware_names(void) {
    static NSDictionary *held;
    static CFAbsoluteTime at;
    if (held && CFAbsoluteTimeGetCurrent() - at < 15) return held;
    NSMutableDictionary *out = [NSMutableDictionary new];
    NSArray *all = CFBridgingRelease(SCNetworkInterfaceCopyAll());
    for (id item in all) {
        SCNetworkInterfaceRef i = (__bridge SCNetworkInterfaceRef)item;
        NSString *bsd = (__bridge NSString *)SCNetworkInterfaceGetBSDName(i);
        if (!bsd) continue;
        out[bsd] = @{
            @"name": (__bridge NSString *)SCNetworkInterfaceGetLocalizedDisplayName(i) ?: bsd,
            @"type": (__bridge NSString *)SCNetworkInterfaceGetInterfaceType(i) ?: @"",
        };
    }
    held = out;
    at = CFAbsoluteTimeGetCurrent();
    return out;
}

static NSArray *links(void) {
    int mib[] = {CTL_NET, PF_ROUTE, 0, 0, NET_RT_IFLIST2, 0};
    size_t len = 0;
    if (sysctl(mib, 6, NULL, &len, NULL, 0) != 0) return @[];
    NSMutableData *data = [NSMutableData dataWithLength:len];
    if (sysctl(mib, 6, data.mutableBytes, &len, NULL, 0) != 0) return @[];
    NSDictionary *names = hardware_names();
    NSMutableArray *out = [NSMutableArray new];
    const char *at = data.bytes, *end = at + len;
    while (at + sizeof(struct if_msghdr) <= end) {
        const struct if_msghdr *head = (const struct if_msghdr *)at;
        if (head->ifm_msglen == 0) break;
        if (head->ifm_type == RTM_IFINFO2 && at + sizeof(struct if_msghdr2) <= end) {
            const struct if_msghdr2 *m = (const struct if_msghdr2 *)at;
            char name[IF_NAMESIZE] = {0};
            if (if_indextoname(m->ifm_index, name)) {
                NSDictionary *hw = names[@(name)];
                [out addObject:@{
                    @"index": @(m->ifm_index),
                    @"name": @(name),
                    @"label": hw[@"name"] ?: @"",
                    @"kind": hw[@"type"] ?: @"",
                    @"up": (((m->ifm_flags & IFF_UP) && (m->ifm_flags & IFF_RUNNING)) ? @YES : @NO),
                    @"loopback": ((m->ifm_flags & IFF_LOOPBACK) ? @YES : @NO),
                    @"in": @(m->ifm_data.ifi_ibytes),
                    @"out": @(m->ifm_data.ifi_obytes),
                    @"packets_in": @(m->ifm_data.ifi_ipackets),
                    @"packets_out": @(m->ifm_data.ifi_opackets),
                    @"speed": @(m->ifm_data.ifi_baudrate),
                }];
            }
        }
        at += head->ifm_msglen;
    }
    return out;
}

static id search(io_registry_entry_t entry, NSString *key) {
    return CFBridgingRelease(IORegistryEntrySearchCFProperty(entry, kIOServicePlane, (__bridge CFStringRef)key, kCFAllocatorDefault,
                                                             kIORegistryIterateRecursively | kIORegistryIterateParents));
}

static NSArray *disks(void) {
    NSMutableArray *out = [NSMutableArray new];
    io_iterator_t list = 0;
    if (IOServiceGetMatchingServices(kIOMainPortDefault, IOServiceMatching(kIOBlockStorageDriverClass), &list) != KERN_SUCCESS) return out;
    io_registry_entry_t driver;
    while ((driver = IOIteratorNext(list))) {
        NSDictionary *stats = CFBridgingRelease(IORegistryEntryCreateCFProperty(driver, CFSTR(kIOBlockStorageDriverStatisticsKey), kCFAllocatorDefault, 0));
        NSDictionary *device = search(driver, @kIOPropertyDeviceCharacteristicsKey);
        NSDictionary *path = search(driver, @kIOPropertyProtocolCharacteristicsKey);
        uint64_t id = 0;
        IORegistryEntryGetRegistryEntryID(driver, &id);
        NSString *bsd = CFBridgingRelease(IORegistryEntrySearchCFProperty(driver, kIOServicePlane, CFSTR("BSD Name"), kCFAllocatorDefault, kIORegistryIterateRecursively));
        if (stats) {
            [out addObject:@{
                @"id": @(id),
                @"bsd": bsd ?: @"",
                @"name": [device[@kIOPropertyProductNameKey] ?: @"" stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceCharacterSet],
                @"through": path[@kIOPropertyPhysicalInterconnectTypeKey] ?: @"",
                @"where": path[@kIOPropertyPhysicalInterconnectLocationKey] ?: @"",
                @"in": stats[@kIOBlockStorageDriverStatisticsBytesReadKey] ?: @0,
                @"out": stats[@kIOBlockStorageDriverStatisticsBytesWrittenKey] ?: @0,
                @"packets_in": stats[@kIOBlockStorageDriverStatisticsReadsKey] ?: @0,
                @"packets_out": stats[@kIOBlockStorageDriverStatisticsWritesKey] ?: @0,
            }];
        }
        IOObjectRelease(driver);
    }
    IOObjectRelease(list);
    return out;
}

static NSData *audio_data(AudioObjectID object, AudioObjectPropertySelector selector, AudioObjectPropertyScope scope) {
    AudioObjectPropertyAddress at = {selector, scope, kAudioObjectPropertyElementMain};
    if (!AudioObjectHasProperty(object, &at)) return nil;
    UInt32 size = 0;
    if (AudioObjectGetPropertyDataSize(object, &at, 0, NULL, &size) != noErr) return nil;
    NSMutableData *data = [NSMutableData dataWithLength:size];
    if (AudioObjectGetPropertyData(object, &at, 0, NULL, &size, data.mutableBytes) != noErr) return nil;
    data.length = size;
    return data;
}

static UInt32 audio_number(AudioObjectID object, AudioObjectPropertySelector selector, AudioObjectPropertyScope scope, UInt32 otherwise) {
    NSData *d = audio_data(object, selector, scope);
    return d.length >= 4 ? *(const UInt32 *)d.bytes : otherwise;
}

static NSString *audio_text(AudioObjectID object, AudioObjectPropertySelector selector, AudioObjectPropertyScope scope) {
    AudioObjectPropertyAddress at = {selector, scope, kAudioObjectPropertyElementMain};
    CFStringRef text = NULL;
    UInt32 size = sizeof text;
    if (!AudioObjectHasProperty(object, &at) || AudioObjectGetPropertyData(object, &at, 0, NULL, &size, &text) != noErr || !text) return @"";
    return CFBridgingRelease(text);
}

static NSString *code(UInt32 v) {
    char text[5] = {(char)(v >> 24), (char)(v >> 16), (char)(v >> 8), (char)v, 0};
    return v ? @(text) ?: @"" : @"";
}

static NSDictionary *audio_side(AudioObjectID device, AudioObjectPropertyScope scope) {
    NSData *list = audio_data(device, kAudioDevicePropertyStreams, scope);
    NSUInteger count = list.length / sizeof(AudioObjectID);
    if (!count) return nil;
    UInt32 frame = 0, channels = 0, bits = 0, active = 0;
    Float64 rate = 0;
    const AudioObjectID *streams = list.bytes;
    for (NSUInteger i = 0; i < count; i++) {
        NSData *d = audio_data(streams[i], kAudioStreamPropertyPhysicalFormat, kAudioObjectPropertyScopeGlobal);
        if (d.length < sizeof(AudioStreamBasicDescription)) continue;
        const AudioStreamBasicDescription *f = d.bytes;
        frame += f->mBytesPerFrame;
        channels += f->mChannelsPerFrame;
        bits = MAX(bits, f->mBitsPerChannel);
        rate = MAX(rate, f->mSampleRate);
        active += audio_number(streams[i], kAudioStreamPropertyIsActive, kAudioObjectPropertyScopeGlobal, 0);
    }
    UInt32 source = audio_number(device, kAudioDevicePropertyDataSource, scope, 0);
    return @{
        @"frame": @(frame), @"channels": @(channels), @"bits": @(bits), @"rate": @(rate), @"active": @(active),
        @"source": code(source),
            };
}

typedef struct {
    double frames;
    uint64_t at;
    BOOL on;
} oh_tally;

static NSMutableDictionary<NSString *, NSMutableData *> *tallies;
static NSMutableSet<NSString *> *watched;
static dispatch_queue_t audio_queue;

static double seconds_between(uint64_t a, uint64_t b) {
    static mach_timebase_info_data_t base;
    if (!base.denom) mach_timebase_info(&base);
    return b > a ? (double)(b - a) * base.numer / base.denom / 1e9 : 0;
}

static double actual_rate(AudioObjectID d, double otherwise) {
    NSData *r = audio_data(d, kAudioDevicePropertyActualSampleRate, kAudioObjectPropertyScopeGlobal);
    double v = r.length >= 8 ? *(const Float64 *)r.bytes : 0;
    return v > 1000 ? v : otherwise;
}

static double advance(NSString *key, BOOL on, double rate, uint64_t at) {
    NSMutableData *held = tallies[key];
    if (!held) {
        held = [NSMutableData dataWithLength:sizeof(oh_tally)];
        ((oh_tally *)held.mutableBytes)->at = at;
        tallies[key] = held;
    }
    oh_tally *t = held.mutableBytes;
    if (t->on) t->frames += seconds_between(t->at, at) * rate;
    t->at = at;
    t->on = on;
    return t->frames;
}

static BOOL running(AudioObjectID d) {
    return audio_number(d, kAudioDevicePropertyDeviceIsRunningSomewhere, kAudioObjectPropertyScopeGlobal, 0) != 0;
}

static BOOL side_running(AudioObjectID d, BOOL input, BOOL both, NSArray *users) {
    if (!running(d)) return NO;
    if (!both || !users) return YES;
    for (NSDictionary *u in users) {
        if ([u[input ? @"in" : @"out"] boolValue] && [u[input ? @"in_devices" : @"out_devices"] containsObject:@(d)]) return YES;
    }
    return NO;
}

static NSArray *audio_users(void);

static void tally_device(AudioObjectID d, NSDictionary *in, NSDictionary *o, NSArray *users, NSMutableDictionary *row) {
    NSString *uid = audio_text(d, kAudioDevicePropertyDeviceUID, kAudioObjectPropertyScopeGlobal);
    uint64_t at = mach_absolute_time();
    for (int input = 0; input < 2; input++) {
        NSDictionary *side = input ? in : o;
        if (!side) continue;
        BOOL on = side_running(d, input, in && o, users);
        double frames = advance([uid stringByAppendingString:input ? @"/in" : @"/out"], on, actual_rate(d, [side[@"rate"] doubleValue]), at);
        NSMutableDictionary *more = [side mutableCopy];
        more[@"frames"] = @(frames);
        more[@"running"] = on ? @YES : @NO;
        row[input ? @"in" : @"out"] = more;
    }
}

static void watch_device(AudioObjectID d, NSString *uid) {
    if ([watched containsObject:uid]) return;
    [watched addObject:uid];
    AudioObjectPropertyAddress at = {kAudioDevicePropertyDeviceIsRunningSomewhere, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};
    AudioObjectAddPropertyListenerBlock(d, &at, audio_queue, ^(__unused UInt32 n, __unused const AudioObjectPropertyAddress *a) {
        tally_device(d, audio_side(d, kAudioObjectPropertyScopeInput), audio_side(d, kAudioObjectPropertyScopeOutput), audio_users(), [NSMutableDictionary new]);
    });
}

static NSArray *audio_now(void) {
    NSMutableArray *out = [NSMutableArray new];
    NSArray *users = audio_users();
    NSData *list = audio_data(kAudioObjectSystemObject, kAudioHardwarePropertyDevices, kAudioObjectPropertyScopeGlobal);
    const AudioObjectID *devices = list.bytes;
    for (NSUInteger i = 0; i < list.length / sizeof(AudioObjectID); i++) {
        AudioObjectID d = devices[i];
        UInt32 transport = audio_number(d, kAudioDevicePropertyTransportType, kAudioObjectPropertyScopeGlobal, 0);
        if (transport == kAudioDeviceTransportTypeAggregate || transport == kAudioDeviceTransportTypeAutoAggregate) continue;
        NSString *uid = audio_text(d, kAudioDevicePropertyDeviceUID, kAudioObjectPropertyScopeGlobal);
        watch_device(d, uid);
        NSMutableDictionary *row = [@{
            @"id": @(d),
            @"uid": uid,
            @"name": audio_text(d, kAudioObjectPropertyName, kAudioObjectPropertyScopeGlobal),
            @"transport": code(transport),
        } mutableCopy];
        tally_device(d, audio_side(d, kAudioObjectPropertyScopeInput), audio_side(d, kAudioObjectPropertyScopeOutput), users, row);
        [out addObject:row];
    }
    return out;
}

static NSArray *audio(void) {
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        tallies = [NSMutableDictionary new];
        watched = [NSMutableSet new];
        audio_queue = dispatch_queue_create("si.prlabs.trmbl.audio", DISPATCH_QUEUE_SERIAL);
    });
    __block NSArray *out;
    dispatch_sync(audio_queue, ^{
        out = audio_now();
    });
    return out;
}

static NSArray *audio_users(void) {
    NSMutableArray *out = [NSMutableArray new];
    if (@available(macOS 14.2, *)) {
        NSData *list = audio_data(kAudioObjectSystemObject, kAudioHardwarePropertyProcessObjectList, kAudioObjectPropertyScopeGlobal);
        const AudioObjectID *all = list.bytes;
        for (NSUInteger i = 0; i < list.length / sizeof(AudioObjectID); i++) {
            AudioObjectID o = all[i];
            BOOL in = audio_number(o, kAudioProcessPropertyIsRunningInput, kAudioObjectPropertyScopeGlobal, 0) != 0;
            BOOL play = audio_number(o, kAudioProcessPropertyIsRunningOutput, kAudioObjectPropertyScopeGlobal, 0) != 0;
            if (!in && !play) continue;
            NSMutableArray *ins = [NSMutableArray new], *outs = [NSMutableArray new];
            NSData *di = audio_data(o, kAudioProcessPropertyDevices, kAudioObjectPropertyScopeInput);
            NSData *dd = audio_data(o, kAudioProcessPropertyDevices, kAudioObjectPropertyScopeOutput);
            for (NSUInteger k = 0; k < di.length / 4; k++) [ins addObject:@(((const UInt32 *)di.bytes)[k])];
            for (NSUInteger k = 0; k < dd.length / 4; k++) [outs addObject:@(((const UInt32 *)dd.bytes)[k])];
            [out addObject:@{
                @"pid": @(audio_number(o, kAudioProcessPropertyPID, kAudioObjectPropertyScopeGlobal, 0)),
                @"in": (in ? @YES : @NO), @"out": (play ? @YES : @NO), @"in_devices": ins, @"out_devices": outs,
            }];
        }
    }
    return out;
}

static NSArray *cameras(void) {
    NSMutableArray *out = [NSMutableArray new];
    CMIOObjectPropertyAddress at = {kCMIOHardwarePropertyDevices, kCMIOObjectPropertyScopeGlobal, kCMIOObjectPropertyElementMain};
    UInt32 size = 0, used = 0;
    if (CMIOObjectGetPropertyDataSize(kCMIOObjectSystemObject, &at, 0, NULL, &size) != noErr || !size) return out;
    NSMutableData *list = [NSMutableData dataWithLength:size];
    if (CMIOObjectGetPropertyData(kCMIOObjectSystemObject, &at, 0, NULL, size, &used, list.mutableBytes) != noErr) return out;
    const CMIOObjectID *all = list.bytes;
    for (UInt32 i = 0; i < used / sizeof(CMIOObjectID); i++) {
        CFStringRef name = NULL;
        UInt32 got = 0, running = 0;
        CMIOObjectPropertyAddress n = {kCMIOObjectPropertyName, kCMIOObjectPropertyScopeGlobal, kCMIOObjectPropertyElementMain};
        CMIOObjectGetPropertyData(all[i], &n, 0, NULL, sizeof name, &got, &name);
        CMIOObjectPropertyAddress r = {kCMIODevicePropertyDeviceIsRunningSomewhere, kCMIOObjectPropertyScopeWildcard, kCMIOObjectPropertyElementWildcard};
        CMIOObjectGetPropertyData(all[i], &r, 0, NULL, sizeof running, &got, &running);
        [out addObject:@{@"id": @(all[i]), @"name": CFBridgingRelease(name) ?: @"Camera", @"running": (running ? @YES : @NO)}];
    }
    return out;
}

static NSArray *sockets(void) {
    NSMutableArray *out = [NSMutableArray new];
    io_iterator_t list = 0;
    if (IOServiceGetMatchingServices(kIOMainPortDefault, IOServiceMatching("IOPort"), &list) != KERN_SUCCESS) return out;
    io_registry_entry_t port;
    while ((port = IOIteratorNext(list))) {
        NSString *type = CFBridgingRelease(IORegistryEntryCreateCFProperty(port, CFSTR("PortTypeDescription"), kCFAllocatorDefault, 0));
        NSNumber *number = CFBridgingRelease(IORegistryEntryCreateCFProperty(port, CFSTR("PortNumber"), kCFAllocatorDefault, 0));
        NSNumber *active = CFBridgingRelease(IORegistryEntryCreateCFProperty(port, CFSTR("ConnectionActive"), kCFAllocatorDefault, 0));
        NSArray *through = CFBridgingRelease(IORegistryEntryCreateCFProperty(port, CFSTR("TransportsActive"), kCFAllocatorDefault, 0));
        if (type) {
            [out addObject:@{@"type": type, @"number": number ?: @0, @"active": (active.boolValue ? @YES : @NO), @"through": through ?: @[]}];
        }
        IOObjectRelease(port);
    }
    IOObjectRelease(list);
    return out;
}

static NSArray *usb(void) {
    NSMutableArray *out = [NSMutableArray new];
    io_iterator_t list = 0;
    if (IOServiceGetMatchingServices(kIOMainPortDefault, IOServiceMatching("IOUSBHostDevice"), &list) != KERN_SUCCESS) return out;
    io_registry_entry_t device;
    while ((device = IOIteratorNext(list))) {
        NSString *name = CFBridgingRelease(IORegistryEntryCreateCFProperty(device, CFSTR("USB Product Name"), kCFAllocatorDefault, 0));
        NSNumber *where = CFBridgingRelease(IORegistryEntryCreateCFProperty(device, CFSTR("locationID"), kCFAllocatorDefault, 0));
        NSNumber *hub = CFBridgingRelease(IORegistryEntryCreateCFProperty(device, CFSTR("bDeviceClass"), kCFAllocatorDefault, 0));
        if (hub.intValue != 9) [out addObject:@{@"name": name ?: @"USB device", @"where": where ?: @0}];
        IOObjectRelease(device);
    }
    IOObjectRelease(list);
    return out;
}

char *oh_ports(void) {
    @autoreleasepool {
        NSArray *sound = audio();
        double sound_at = seconds_between(0, mach_absolute_time());
        NSArray *blocks = disks();
        double blocks_at = seconds_between(0, mach_absolute_time());
        NSDictionary *all = @{
            @"links": links(), @"disks": blocks, @"audio": sound, @"sound_at": @(sound_at), @"disks_at": @(blocks_at), @"audio_users": audio_users(), @"cameras": cameras(), @"sockets": sockets(), @"usb": usb(),
        };
        NSData *json = [NSJSONSerialization dataWithJSONObject:all options:0 error:nil];
        if (!json) return NULL;
        char *out = malloc(json.length + 1);
        memcpy(out, json.bytes, json.length);
        out[json.length] = 0;
        return out;
    }
}

double oh_clock(void) {
    return seconds_between(0, mach_absolute_time());
}

void oh_free(char *text) {
    free(text);
}
