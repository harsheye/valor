#import <IOKit/pwr_mgt/IOPMLib.h>

IOPMAssertionID valor_assert_awake(bool display) {
    IOPMAssertionID id = kIOPMNullAssertionID;
    IOReturn result = IOPMAssertionCreateWithName(
        display ? kIOPMAssertionTypePreventUserIdleDisplaySleep
                : kIOPMAssertionTypePreventUserIdleSystemSleep,
        kIOPMAssertionLevelOn, CFSTR("Valor media playback"), &id);
    return result == kIOReturnSuccess ? id : kIOPMNullAssertionID;
}
