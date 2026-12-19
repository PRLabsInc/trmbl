#import <CoreWLAN/CoreWLAN.h>
#include <string.h>

static const char *oh_security_name(CWSecurity s) {
    switch (s) {
        case kCWSecurityNone: return "None";
        case kCWSecurityWEP: return "WEP";
        case kCWSecurityDynamicWEP: return "Dynamic WEP";
        case kCWSecurityWPAPersonal: return "WPA Personal";
        case kCWSecurityWPAPersonalMixed: return "WPA/WPA2 Personal";
        case kCWSecurityWPA2Personal: return "WPA2 Personal";
        case kCWSecurityPersonal: return "WPA2 Personal";
        case kCWSecurityWPAEnterprise: return "WPA Enterprise";
        case kCWSecurityWPAEnterpriseMixed: return "WPA/WPA2 Enterprise";
        case kCWSecurityWPA2Enterprise: return "WPA2 Enterprise";
        case kCWSecurityEnterprise: return "WPA2 Enterprise";
        case kCWSecurityWPA3Personal: return "WPA3 Personal";
        case kCWSecurityWPA3Enterprise: return "WPA3 Enterprise";
        case kCWSecurityWPA3Transition: return "WPA2/WPA3 Personal";
        case kCWSecurityOWE: return "Open (enhanced)";
        case kCWSecurityOWETransition: return "Open (enhanced)";
        default: return "";
    }
}

int oh_wifi(char *security, size_t len) {
    @autoreleasepool {
        security[0] = 0;
        CWInterface *wifi = [CWWiFiClient sharedWiFiClient].interface;
        if (!wifi || !wifi.powerOn || wifi.interfaceMode != kCWInterfaceModeStation) return 0;
        CWSecurity s = wifi.security;
        if (s == kCWSecurityUnknown) return 0;
        strlcpy(security, oh_security_name(s), len);
        return 1;
    }
}
