#import <Foundation/Foundation.h>

NS_ASSUME_NONNULL_BEGIN

/// One decoded Xbox 360 input report (the standard 20-byte `00 14 …` message).
typedef struct {
    uint16_t buttons;      ///< NRXInputButton bit mask
    uint8_t leftTrigger;
    uint8_t rightTrigger;
    int16_t leftX, leftY;  ///< -32768…32767, Y+ = up (XInput convention)
    int16_t rightX, rightY;
} NRXInputState;

typedef NS_OPTIONS(uint16_t, NRXInputButton) {
    NRXInputButtonDPadUp     = 1 << 0,
    NRXInputButtonDPadDown   = 1 << 1,
    NRXInputButtonDPadLeft   = 1 << 2,
    NRXInputButtonDPadRight  = 1 << 3,
    NRXInputButtonStart      = 1 << 4,
    NRXInputButtonBack       = 1 << 5,
    NRXInputButtonLeftStick  = 1 << 6,
    NRXInputButtonRightStick = 1 << 7,
    NRXInputButtonLB         = 1 << 8,
    NRXInputButtonRB         = 1 << 9,
    NRXInputButtonGuide      = 1 << 10,
    NRXInputButtonA          = 1 << 12,
    NRXInputButtonB          = 1 << 13,
    NRXInputButtonX          = 1 << 14,
    NRXInputButtonY          = 1 << 15,
};

/// Reads a driverless XInput (USB class FF/5D/01) interface from user space with IOUSBHost.
/// macOS attaches no driver to such interfaces, so they are invisible to HID, hidutil and Karabiner,
/// but any process can open them without entitlement or TCC permission.
@interface NRXInputReader : NSObject

- (instancetype)initWithVendorID:(uint16_t)vendorID
                       productID:(uint16_t)productID
                 interfaceNumber:(uint8_t)interfaceNumber NS_DESIGNATED_INITIALIZER;
- (instancetype)init NS_UNAVAILABLE;

/// Opens the interface and streams reports. Both handlers run on the reader's private serial queue.
/// The error handler fires once if streaming stops unexpectedly (e.g. device unplugged).
- (BOOL)startWithStateHandler:(void (^)(NRXInputState state))stateHandler
                 errorHandler:(nullable void (^)(NSError *error))errorHandler
                        error:(NSError **)error;

/// Stops streaming and closes the interface. Safe to call from any thread, including the handlers.
- (void)stop;

@end

NS_ASSUME_NONNULL_END
