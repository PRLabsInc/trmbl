#import <Foundation/Foundation.h>
#import <dlfcn.h>
#import <sys/socket.h>
#import <mach/mach_time.h>

typedef struct {
    uint64_t source;
    int32_t kind;
    int32_t pid;
    int32_t epid;
    int32_t proto;
    uint32_t flags;
    uint64_t tx;
    uint64_t rx;
    const char *name;
    const uint8_t *local;
    uint32_t local_len;
    const uint8_t *remote;
    uint32_t remote_len;
} oh_event;

typedef void (*oh_callback)(const oh_event *event, void *context);

typedef void *(*create_fn)(CFAllocatorRef, dispatch_queue_t, void (^)(void *, void *));
typedef void (*add_fn)(void *, uint64_t, uint64_t);
typedef void (*set_dict_fn)(void *, void (^)(CFDictionaryRef));
typedef void (*set_void_fn)(void *, void (^)(void));
typedef void (*query_fn)(void *);
typedef void (*query_all_fn)(void *, void (^)(void));

static create_fn p_create;
static set_dict_fn p_set_description;
static set_dict_fn p_set_counts;
static set_void_fn p_set_removed;
static query_fn p_query_description;
static query_all_fn p_query_all;

static dispatch_queue_t queue;
static void *manager;
static oh_callback callback;
static void *context;
static NSMutableDictionary<NSNumber *, NSMutableDictionary *> *sources;
static uint64_t next_source = 1;
static uint64_t started;
static mach_timebase_info_data_t timebase;

static uint64_t to_ns(uint64_t ticks) {
    return ticks * timebase.numer / timebase.denom;
}

static const uint64_t ENUMERATION_WINDOW_NS = 1000000000ull;

static void emit(NSNumber *key, int kind) {
    NSDictionary *d = sources[key];
    if (!d[@"processName"] && !d[@"processID"]) return;
    if ([d[@"preexisting"] boolValue] && !d[@"baseTx"]) return;
    NSString *name = d[@"processName"];
    NSData *local = d[@"localAddress"];
    NSData *remote = d[@"remoteAddress"];
    oh_event e = {0};
    e.source = key.unsignedLongLongValue;
    e.kind = kind;
    e.pid = [d[@"processID"] intValue];
    e.epid = [d[@"epid"] intValue];
    e.proto = [d[@"provider"] isEqual:@"UDP"] ? 17 : 6;
    if ([d[@"ifLoopback"] boolValue]) e.flags |= 1;
    if ([d[@"ifAWDL"] boolValue]) e.flags |= 2;
    e.flags |= ([d[@"interface"] unsignedIntValue] & 0xffff) << 16;
    uint64_t tx = [d[@"txBytes"] unsignedLongLongValue];
    uint64_t rx = [d[@"rxBytes"] unsignedLongLongValue];
    uint64_t base_tx = [d[@"baseTx"] unsignedLongLongValue];
    uint64_t base_rx = [d[@"baseRx"] unsignedLongLongValue];
    e.tx = tx > base_tx ? tx - base_tx : 0;
    e.rx = rx > base_rx ? rx - base_rx : 0;
    if ([d[@"preexisting"] boolValue]) e.flags |= 4;
    e.name = name.UTF8String;
    if ([local isKindOfClass:NSData.class]) {
        e.local = local.bytes;
        e.local_len = (uint32_t)local.length;
    }
    if ([remote isKindOfClass:NSData.class]) {
        e.remote = remote.bytes;
        e.remote_len = (uint32_t)remote.length;
    }
    callback(&e, context);
}

static void merge(NSNumber *key, CFDictionaryRef raw, BOOL description) {
    if (!raw) return;
    NSMutableDictionary *d = sources[key];
    if (!d) return;
    [d addEntriesFromDictionary:(__bridge NSDictionary *)raw];
    if (description) d[@"described"] = @YES;
}

int oh_nstat_start(oh_callback cb, void *ctx) {
    void *h = dlopen("/System/Library/PrivateFrameworks/NetworkStatistics.framework/NetworkStatistics", RTLD_NOW);
    if (!h) return 1;
    p_create = (create_fn)dlsym(h, "NStatManagerCreate");
    add_fn add_tcp = (add_fn)dlsym(h, "NStatManagerAddAllTCPWithFilter");
    add_fn add_udp = (add_fn)dlsym(h, "NStatManagerAddAllUDPWithFilter");
    p_set_description = (set_dict_fn)dlsym(h, "NStatSourceSetDescriptionBlock");
    p_set_counts = (set_dict_fn)dlsym(h, "NStatSourceSetCountsBlock");
    p_set_removed = (set_void_fn)dlsym(h, "NStatSourceSetRemovedBlock");
    p_query_description = (query_fn)dlsym(h, "NStatSourceQueryDescription");
    p_query_all = (query_all_fn)dlsym(h, "NStatManagerQueryAllSourcesUpdate");
    if (!p_create || !add_tcp || !add_udp || !p_set_description || !p_set_counts || !p_set_removed || !p_query_description || !p_query_all) return 2;
    mach_timebase_info(&timebase);
    started = mach_absolute_time();
    callback = cb;
    context = ctx;
    sources = [NSMutableDictionary new];
    queue = dispatch_queue_create("si.prlabs.trmbl.traffic", DISPATCH_QUEUE_SERIAL);
    manager = p_create(kCFAllocatorDefault, queue, ^(void *source, __unused void *extra) {
        NSNumber *key = @(next_source++);
        BOOL preexisting = to_ns(mach_absolute_time() - started) < ENUMERATION_WINDOW_NS;
        sources[key] = [@{@"preexisting": @(preexisting)} mutableCopy];
        p_set_description(source, ^(CFDictionaryRef raw) {
            merge(key, raw, YES);
            emit(key, 1);
        });
        p_set_counts(source, ^(CFDictionaryRef raw) {
            merge(key, raw, NO);
            NSMutableDictionary *d = sources[key];
            if ([d[@"preexisting"] boolValue] && !d[@"baseTx"]) {
                d[@"baseTx"] = d[@"txBytes"] ?: @0;
                d[@"baseRx"] = d[@"rxBytes"] ?: @0;
            }
            if (sources[key][@"described"]) emit(key, 1);
        });
        p_set_removed(source, ^{
            emit(key, 2);
            [sources removeObjectForKey:key];
        });
        p_query_description(source);
    });
    if (!manager) return 3;
    dispatch_async(queue, ^{
        add_tcp(manager, 0, 0);
        add_udp(manager, 0, 0);
    });
    return 0;
}

void oh_nstat_poll(void) {
    if (!manager) return;
    dispatch_async(queue, ^{
        p_query_all(manager, ^{});
    });
}
