#import <IOKit/pwr_mgt/IOPMLib.h>
#import <Foundation/Foundation.h>

// Owned by the Rust playback guard. Keep sleep policy independent.
void *valor_begin_playback_priority(void) {
    id activity = [NSProcessInfo.processInfo beginActivityWithOptions:
        NSActivityUserInitiatedAllowingIdleSystemSleep | NSActivityLatencyCritical
        reason:@"Valor low-latency playback"];
    return (__bridge_retained void *)activity;
}

void valor_end_playback_priority(void *token) {
    [NSProcessInfo.processInfo endActivity:(__bridge_transfer id)token];
}

IOPMAssertionID valor_assert_awake(bool display) {
    IOPMAssertionID id = kIOPMNullAssertionID;
    IOReturn result = IOPMAssertionCreateWithName(
        display ? kIOPMAssertionTypePreventUserIdleDisplaySleep
                : kIOPMAssertionTypePreventUserIdleSystemSleep,
        kIOPMAssertionLevelOn, CFSTR("Valor media playback"), &id);
    return result == kIOReturnSuccess ? id : kIOPMNullAssertionID;
}
