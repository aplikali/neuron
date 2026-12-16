// Read-only macOS transport for the Tartarus V2 Pro. Both channels share one
// serial queue. Only the vendor-specific XInput interface is opened via USB.
#import <IOKit/hid/IOHIDManager.h>
#import <IOUSBHost/IOUSBHost.h>

typedef void (*Receive)(void *, uint32_t, uint8_t, const uint8_t *, size_t);

// A fresh token on each HID attachment prevents delayed retries from opening
// a different device that has since appeared at the same USB location.
@interface NRStickPort : NSObject
@property(nonatomic, strong) IOUSBHostInterface *usb;
@property(nonatomic) unsigned failures;
@end
@implementation NRStickPort
@end

@interface NRStickReader : NSObject {
@public
    IOHIDManagerRef manager;
    dispatch_queue_t queue;
    void *context;
    Receive receive;
    NSSet<NSNumber *> *allowed;
    NSMutableSet<NSNumber *> *present;
    NSNumber *external;
    NSMutableDictionary<NSNumber *, NRStickPort *> *ports;
}
@end

@implementation NRStickReader
// The HID interface can appear before XInput. Retry only on failure, on the
// reader queue, and reset the budget only after a successful transfer.
- (void)retryXInput:(NSNumber *)location {
    NRStickPort *port = ports[location];
    if (!port || port.failures >= 3) return;
    int64_t delay = (250 * NSEC_PER_MSEC) << port.failures++;
    __weak NRStickReader *weak = self;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, delay), queue, ^{
        NRStickReader *reader = weak;
        if (!reader || !reader->context || reader->ports[location] != port || port.usb) return;
        [reader connectXInput:location];
    });
}

- (void)readFailed:(NSNumber *)location {
    NRStickPort *port = ports[location];
    IOUSBHostInterface *usb = port.usb;
    port.usb = nil;
    [usb destroy];
    receive(context, location.unsignedIntValue, 1, NULL, 0);
    [self retryXInput:location];
}

- (void)readPipe:(IOUSBHostPipe *)pipe data:(NSMutableData *)data location:(NSNumber *)location {
    __weak NRStickReader *weak = self;
    IOUSBHostInterface *device = ports[location].usb;
    BOOL queued = [pipe enqueueIORequestWithData:data completionTimeout:0 error:NULL
       completionHandler:^(IOReturn status, NSUInteger length) {
        NRStickReader *reader = weak;
        if (!reader || !reader->context || reader->ports[location].usb != device) return;
        if (status == kIOReturnSuccess) {
            reader->ports[location].failures = 0;
            reader->receive(reader->context, location.unsignedIntValue, 1, data.bytes, length);
            [reader readPipe:pipe data:data location:location];
        } else {
            [reader readFailed:location];
        }
    }];
    if (!queued) [self readFailed:location];
}

- (void)connectXInput:(NSNumber *)location {
    if (![self openXInput:location]) [self retryXInput:location];
}

- (BOOL)openXInput:(NSNumber *)location {
    CFMutableDictionaryRef match = [IOUSBHostInterface
        createMatchingDictionaryWithVendorID:@0x1532 productID:@0x02eb bcdDevice:nil
        interfaceNumber:@0 configurationValue:@1 interfaceClass:@0xff interfaceSubclass:@0x5d
        interfaceProtocol:nil speed:nil productIDArray:nil];
    if (!match) return NO;
    io_iterator_t iter;
    if (IOServiceGetMatchingServices(kIOMainPortDefault, match, &iter) != KERN_SUCCESS) return NO;
    io_service_t service;
    while ((service = IOIteratorNext(iter))) {
        NSNumber *at = CFBridgingRelease(IORegistryEntrySearchCFProperty(service, kIOServicePlane,
            CFSTR("locationID"), kCFAllocatorDefault, kIORegistryIterateParents | kIORegistryIterateRecursively));
        if ([at isEqualToNumber:location]) break;
        IOObjectRelease(service);
    }
    IOObjectRelease(iter);
    if (!service) return NO;
    IOUSBHostInterface *usb = [[IOUSBHostInterface alloc] initWithIOService:service
        options:IOUSBHostObjectInitOptionsNone queue:queue error:NULL interestHandler:nil];
    IOObjectRelease(service);
    if (!usb) return NO;
    const IOUSBEndpointDescriptor *ep = NULL;
    while ((ep = IOUSBGetNextEndpointDescriptor(usb.configurationDescriptor, usb.interfaceDescriptor,
                                                  (const IOUSBDescriptorHeader *)ep))) {
        if (!(ep->bEndpointAddress & 0x80)) continue;
        IOUSBHostPipe *pipe = [usb copyPipeWithAddress:ep->bEndpointAddress error:NULL];
        NSMutableData *data = [usb ioDataWithCapacity:32 error:NULL];
        if (!pipe || !data) break;
        ports[location].usb = usb;
        [self readPipe:pipe data:data location:location];
        return YES;
    }
    [usb destroy];
    return NO;
}
@end

static NSNumber *locationOf(IOHIDDeviceRef device) {
    return (__bridge NSNumber *)IOHIDDeviceGetProperty(device, CFSTR(kIOHIDLocationIDKey));
}
static void releaseExternal(NRStickReader *reader) {
    if (!reader->external) return;
    reader->receive(reader->context, reader->external.unsignedIntValue, 2, NULL, 0);
    reader->external = nil;
}

// The CLI has no physical port in its samples. Only admit them while the
// matching HID device is still the sole keypad. Release on removal even if
// the last CLI sample was held and the process has not exited yet.
bool neuron_stick_external(void *handle, uint32_t port, const uint8_t *report) {
    NRStickReader *reader = (__bridge NRStickReader *)handle;
    __block bool accepted = false;
    dispatch_sync(reader->queue, ^{
        if (!report || reader->present.count != 1 || ![reader->present containsObject:@(port)]
            || reader->ports[@(port)]) {
            releaseExternal(reader);
            return;
        }
        reader->external = @(port);
        reader->receive(reader->context, port, 1, report, 20);
        accepted = true;
    });
    return accepted;
}

static void attached(void *ref, IOReturn status, void *sender, IOHIDDeviceRef device) {
    (void)status; (void)sender;
    NRStickReader *reader = (__bridge NRStickReader *)ref;
    NSNumber *location = locationOf(device);
    if (!reader->context || !location || reader->ports[location]) return;
    [reader->present addObject:location];
    if (reader->present.count > 1) releaseExternal(reader);
    if (reader->allowed && ![reader->allowed containsObject:location]) return;
    reader->ports[location] = [NRStickPort new];
    [reader connectXInput:location];
}
static void removed(void *ref, IOReturn status, void *sender, IOHIDDeviceRef device) {
    (void)status; (void)sender;
    NRStickReader *reader = (__bridge NRStickReader *)ref;
    NSNumber *location = locationOf(device);
    if (!reader->context || !location) return;
    [reader->present removeObject:location];
    if ([reader->external isEqual:location]) releaseExternal(reader);
    if (!reader->ports[location]) return;
    IOUSBHostInterface *usb = reader->ports[location].usb;
    [reader->ports removeObjectForKey:location];
    [usb destroy];
    reader->receive(reader->context, location.unsignedIntValue, 2, NULL, 0);
}
static void report(void *ref, IOReturn status, void *sender, IOHIDReportType type,
                   uint32_t reportID, uint8_t *bytes, CFIndex length) {
    NRStickReader *reader = (__bridge NRStickReader *)ref;
    (void)type;
    if (!reader->context || reportID != 11 || status != kIOReturnSuccess || length <= 0) return;
    if (!sender || CFGetTypeID(sender) != IOHIDDeviceGetTypeID()) return;
    NSNumber *location = locationOf((IOHIDDeviceRef)sender);
    if (location && reader->ports[location]) reader->receive(reader->context, location.unsignedIntValue, 0, bytes, length);
}

static NSSet<NSNumber *> *locations(const uint32_t *allowed, size_t count) {
    if (!allowed) return nil;
    NSMutableSet *result = [NSMutableSet new];
    for (size_t i = 0; i < count; ++i) [result addObject:@(allowed[i])];
    return result;
}

// Change ownership on the reader queue. An unaffected port keeps its pipe,
// its retry token and any held gesture.
void neuron_stick_configure(void *handle, const uint32_t *allowed, size_t count) {
    NRStickReader *reader = (__bridge NRStickReader *)handle;
    NSSet *next = locations(allowed, count);
    dispatch_sync(reader->queue, ^{
        reader->allowed = next;
        for (NSNumber *location in reader->present) {
            NRStickPort *port = reader->ports[location];
            // Refresh the decoder even if ownership stays unchanged. A new
            // input mode may never send a release on the old channel.
            if (port || [reader->external isEqual:location]) {
                reader->receive(reader->context, location.unsignedIntValue, 3, NULL, 0);
            }
            if (next && ![next containsObject:location]) {
                if (!port) continue;
                [reader->ports removeObjectForKey:location];
                [port.usb destroy];
                reader->receive(reader->context, location.unsignedIntValue, 2, NULL, 0);
            } else if (!port) {
                reader->ports[location] = [NRStickPort new];
                [reader connectXInput:location];
            }
        }
    });
}

void *neuron_stick_start(void *context, Receive receive, const uint32_t *allowed, size_t count) {
    NRStickReader *reader = [NRStickReader new];
    reader->queue = dispatch_queue_create("neuron.stick", DISPATCH_QUEUE_SERIAL);
    reader->ports = [NSMutableDictionary new];
    reader->present = [NSMutableSet new];
    reader->allowed = locations(allowed, count);
    reader->context = context;
    reader->receive = receive;
    IOHIDManagerRef manager = IOHIDManagerCreate(kCFAllocatorDefault, 0);
    if (!manager) return NULL;
    reader->manager = manager;
    IOHIDManagerSetDeviceMatching(manager, (__bridge CFDictionaryRef)@{
        @kIOHIDVendorIDKey:@0x1532, @kIOHIDProductIDKey:@0x02eb,
        @kIOHIDPrimaryUsagePageKey:@1, @kIOHIDPrimaryUsageKey:@6
    });
    if (IOHIDManagerOpen(manager, kIOHIDOptionsTypeNone) != kIOReturnSuccess) {
        CFRelease(manager);
        return NULL;
    }
    void *ref = (__bridge void *)reader;
    IOHIDManagerRegisterInputReportCallback(manager, report, ref);
    IOHIDManagerRegisterDeviceMatchingCallback(manager, attached, ref);
    IOHIDManagerRegisterDeviceRemovalCallback(manager, removed, ref);
    IOHIDManagerSetDispatchQueue(manager, reader->queue);
    // Keep the callback target alive until IOKit has finished cancellation.
    IOHIDManagerSetCancelHandler(manager, ^{
        IOHIDManagerClose(reader->manager, 0);
        CFRelease(reader->manager);
    });
    IOHIDManagerActivate(manager);
    return (__bridge_retained void *)reader;
}
void neuron_stick_stop(void *handle) {
    NRStickReader *reader = CFBridgingRelease(handle);
    dispatch_sync(reader->queue, ^{
        reader->context = NULL;
        for (NRStickPort *port in reader->ports.allValues) [port.usb destroy];
        [reader->ports removeAllObjects];
    });
    IOHIDManagerCancel(reader->manager);
}
