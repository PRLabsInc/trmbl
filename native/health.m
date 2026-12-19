#import <Foundation/Foundation.h>
#import <IOKit/IOKitLib.h>
#include <mach/mach.h>
#include <mach/mach_host.h>
#include <sys/sysctl.h>

int oh_cpu_ticks(unsigned long long *busy, unsigned long long *total) {
    host_cpu_load_info_data_t info;
    mach_msg_type_number_t count = HOST_CPU_LOAD_INFO_COUNT;
    if (host_statistics(mach_host_self(), HOST_CPU_LOAD_INFO, (host_info_t)&info, &count) != KERN_SUCCESS) return 0;
    unsigned long long user = info.cpu_ticks[CPU_STATE_USER], sys = info.cpu_ticks[CPU_STATE_SYSTEM], nice = info.cpu_ticks[CPU_STATE_NICE], idle = info.cpu_ticks[CPU_STATE_IDLE];
    *busy = user + sys + nice;
    *total = user + sys + nice + idle;
    return 1;
}

int oh_memory(unsigned long long *used, unsigned long long *total) {
    unsigned long long size = 0;
    size_t len = sizeof(size);
    if (sysctlbyname("hw.memsize", &size, &len, NULL, 0) != 0) return 0;
    vm_statistics64_data_t vm;
    mach_msg_type_number_t count = HOST_VM_INFO64_COUNT;
    if (host_statistics64(mach_host_self(), HOST_VM_INFO64, (host_info64_t)&vm, &count) != KERN_SUCCESS) return 0;
    vm_size_t page = 0;
    host_page_size(mach_host_self(), &page);
    unsigned long long app = (unsigned long long)(vm.internal_page_count - vm.purgeable_count) * page;
    *used = app + (unsigned long long)vm.wire_count * page + (unsigned long long)vm.compressor_page_count * page;
    *total = size;
    return 1;
}

int oh_gpu_busy(void) {
    io_iterator_t it;
    if (IOServiceGetMatchingServices(kIOMainPortDefault, IOServiceMatching("IOAccelerator"), &it) != KERN_SUCCESS) return -1;
    int best = -1;
    io_object_t svc;
    while ((svc = IOIteratorNext(it))) {
        CFDictionaryRef stats = IORegistryEntryCreateCFProperty(svc, CFSTR("PerformanceStatistics"), kCFAllocatorDefault, 0);
        if (stats) {
            CFNumberRef n = CFDictionaryGetValue(stats, CFSTR("Device Utilization %"));
            int v = 0;
            if (n && CFNumberGetValue(n, kCFNumberIntType, &v) && v > best) best = v;
            CFRelease(stats);
        }
        IOObjectRelease(svc);
    }
    IOObjectRelease(it);
    return best;
}

long long oh_idle_seconds(void) {
    io_iterator_t it;
    if (IOServiceGetMatchingServices(kIOMainPortDefault, IOServiceMatching("IOHIDSystem"), &it) != KERN_SUCCESS) return -1;
    long long out = -1;
    io_object_t svc = IOIteratorNext(it);
    if (svc) {
        CFTypeRef t = IORegistryEntryCreateCFProperty(svc, CFSTR("HIDIdleTime"), kCFAllocatorDefault, 0);
        if (t) {
            long long ns = 0;
            if (CFGetTypeID(t) == CFNumberGetTypeID() && CFNumberGetValue((CFNumberRef)t, kCFNumberSInt64Type, &ns)) out = ns / 1000000000LL;
            CFRelease(t);
        }
        IOObjectRelease(svc);
    }
    IOObjectRelease(it);
    return out;
}
