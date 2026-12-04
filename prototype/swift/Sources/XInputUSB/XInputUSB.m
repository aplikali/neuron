#import "XInputUSB.h"
#import <IOUSBHost/IOUSBHost.h>
#import <IOKit/IOMessage.h>

static void *const kReaderQueueKey = (void *)&kReaderQueueKey;

static NSError *NRError(NSInteger code, NSString *message) {
    return [NSError errorWithDomain:@"NRXInputReader" code:code userInfo:@{NSLocalizedDescriptionKey: message}];
}

@implementation NRXInputReader {
    uint16_t _vendorID, _productID;
    uint8_t _interfaceNumber;
    dispatch_queue_t _queue;
    // Everything below is only touched on _queue.
    BOOL _running;
    IOUSBHostInterface *_interface;
    IOUSBHostPipe *_inPipe, *_outPipe;
    NSMutableData *_inBuffer;
    void (^_stateHandler)(NRXInputState);
    void (^_errorHandler)(NSError *);
}

- (instancetype)initWithVendorID:(uint16_t)vendorID productID:(uint16_t)productID interfaceNumber:(uint8_t)interfaceNumber {
    if ((self = [super init])) {
        _vendorID = vendorID;
        _productID = productID;
        _interfaceNumber = interfaceNumber;
        _queue = dispatch_queue_create("neuron.xinput-reader", DISPATCH_QUEUE_SERIAL);
        dispatch_queue_set_specific(_queue, kReaderQueueKey, kReaderQueueKey, NULL);
    }
    return self;
}

- (void)dealloc {
    [self stop];
}

- (void)onQueue:(dispatch_block_t)block {
    if (dispatch_get_specific(kReaderQueueKey) == kReaderQueueKey) block();
    else dispatch_sync(_queue, block);
}

#pragma mark Public

- (BOOL)startWithStateHandler:(void (^)(NRXInputState))stateHandler
                 errorHandler:(void (^)(NSError *))errorHandler
                        error:(NSError **)error {
    __block BOOL ok = NO;
    __block NSError *failure = nil;
    [self onQueue:^{
        if (self->_running) { ok = YES; return; }
        self->_stateHandler = [stateHandler copy];
        self->_errorHandler = [errorHandler copy];
        ok = [self openLocked:&failure];
        if (ok) {
            self->_running = YES;
            [self armReadLocked];
        } else {
            [self teardownLocked];
        }
    }];
    if (!ok && error) *error = failure;
    return ok;
}

- (void)stop {
    [self onQueue:^{
        if (!self->_running) return;
        self->_running = NO;
        [self teardownLocked];
    }];
}

#pragma mark Private (on _queue)

- (BOOL)openLocked:(NSError **)error {
    // USB interface matching requires bConfigurationValue alongside vid/pid/interface number.
    CFMutableDictionaryRef match = [IOUSBHostInterface
        createMatchingDictionaryWithVendorID:@(_vendorID) productID:@(_productID) bcdDevice:nil
                             interfaceNumber:@(_interfaceNumber) configurationValue:@1
                              interfaceClass:nil interfaceSubclass:nil interfaceProtocol:nil
                                       speed:nil productIDArray:nil];
    io_service_t service = IOServiceGetMatchingService(kIOMainPortDefault, match);
    if (!service) {
        *error = NRError(1, [NSString stringWithFormat:@"no USB interface %u on %04x:%04x (device unplugged?)",
                                                       _interfaceNumber, _vendorID, _productID]);
        return NO;
    }

    __weak NRXInputReader *weakSelf = self;
    NSError *e = nil;
    _interface = [[IOUSBHostInterface alloc] initWithIOService:service
                                                       options:IOUSBHostObjectInitOptionsNone
                                                         queue:_queue
                                                         error:&e
                                               interestHandler:^(IOUSBHostObject *object, uint32_t type, void *arg) {
        if (type == kIOMessageServiceIsTerminated) [weakSelf failLocked:NRError(2, @"device disconnected")];
    }];
    IOObjectRelease(service);
    if (!_interface) { *error = e; return NO; }

    const IOUSBConfigurationDescriptor *config = _interface.configurationDescriptor;
    const IOUSBInterfaceDescriptor *iface = _interface.interfaceDescriptor;
    if (iface->bInterfaceClass != 0xFF || iface->bInterfaceSubClass != 0x5D) {
        *error = NRError(3, [NSString stringWithFormat:@"interface %u is not XInput (class %02x/%02x)",
                                                       _interfaceNumber, iface->bInterfaceClass, iface->bInterfaceSubClass]);
        return NO;
    }

    uint8_t inAddress = 0, outAddress = 0;
    const IOUSBEndpointDescriptor *endpoint = NULL;
    while ((endpoint = IOUSBGetNextEndpointDescriptor(config, iface, (const IOUSBDescriptorHeader *)endpoint))) {
        if (endpoint->bEndpointAddress & 0x80) { if (!inAddress) inAddress = endpoint->bEndpointAddress; }
        else if (!outAddress) outAddress = endpoint->bEndpointAddress;
    }
    if (!inAddress) { *error = NRError(4, @"XInput interface has no IN endpoint"); return NO; }

    _inPipe = [_interface copyPipeWithAddress:inAddress error:&e];
    if (!_inPipe) { *error = e; return NO; }
    _inBuffer = [_interface ioDataWithCapacity:32 error:&e];  // fixed length: must not be resized
    if (!_inBuffer) { *error = e; return NO; }

    if (outAddress) {
        _outPipe = [_interface copyPipeWithAddress:outAddress error:nil];
        // Standard 360 "LED: player 1" command, as Linux xpad sends on connect. Best effort.
        NSMutableData *led = [_interface ioDataWithCapacity:3 error:nil];
        if (_outPipe && led) {
            uint8_t *b = led.mutableBytes;
            b[0] = 0x01; b[1] = 0x03; b[2] = 0x06;
            [_outPipe enqueueIORequestWithData:led completionTimeout:0 error:nil completionHandler:nil];
        }
    }
    return YES;
}

- (void)armReadLocked {
    if (!_running) return;
    __weak NRXInputReader *weakSelf = self;
    NSError *e = nil;
    BOOL ok = [_inPipe enqueueIORequestWithData:_inBuffer completionTimeout:0 error:&e
                              completionHandler:^(IOReturn status, NSUInteger length) {
        [weakSelf didReadLocked:status length:length];
    }];
    if (!ok) [self failLocked:e ?: NRError(5, @"cannot enqueue read")];
}

- (void)didReadLocked:(IOReturn)status length:(NSUInteger)length {
    if (!_running) return;
    if (status != kIOReturnSuccess) {
        [self failLocked:NRError(status, [NSString stringWithFormat:@"read failed (0x%08x)", status])];
        return;
    }
    const uint8_t *b = _inBuffer.bytes;
    if (length >= 14 && b[0] == 0x00 && b[1] == 0x14) {
        NRXInputState state = {
            .buttons = (uint16_t)(b[2] | b[3] << 8),
            .leftTrigger = b[4],
            .rightTrigger = b[5],
            .leftX = (int16_t)(uint16_t)(b[6] | b[7] << 8),
            .leftY = (int16_t)(uint16_t)(b[8] | b[9] << 8),
            .rightX = (int16_t)(uint16_t)(b[10] | b[11] << 8),
            .rightY = (int16_t)(uint16_t)(b[12] | b[13] << 8),
        };
        if (_stateHandler) _stateHandler(state);
    }
    [self armReadLocked];
}

- (void)failLocked:(NSError *)error {
    if (!_running) return;
    _running = NO;
    [self teardownLocked];
    if (_errorHandler) _errorHandler(error);
}

- (void)teardownLocked {
    [_inPipe abortWithOption:IOUSBHostAbortOptionSynchronous error:nil];
    [_outPipe abortWithOption:IOUSBHostAbortOptionSynchronous error:nil];
    [_interface destroy];
    _inPipe = nil;
    _outPipe = nil;
    _inBuffer = nil;
    _interface = nil;
}

@end
