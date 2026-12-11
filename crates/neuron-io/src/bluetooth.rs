//! Razer devices over Bluetooth Low Energy, through CoreBluetooth: their vendor GATT service
//! (`neuron_devices::razer::ble`), on the link macOS already holds for the device's HID.
//!
//! Only used from the device thread (`DeviceService`), like hidapi. CoreBluetooth calls the
//! delegate on a serial queue of its own; the delegate only passes on what it receives, over a
//! channel, and the device thread waits for it. One request at a time, as the protocol wants.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use dispatch2::{DispatchQueue, DispatchRetained};
use neuron_devices::razer::ble::{self, Key, Reply};

use crate::razer_ble::BluetoothLink;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{AllocAnyThread, DefinedClass, define_class, msg_send};
use objc2_core_bluetooth::{
    CBAttribute, CBCentralManager, CBCentralManagerDelegate, CBCharacteristic, CBCharacteristicWriteType,
    CBManagerState, CBPeripheral, CBPeripheralDelegate, CBPeripheralState, CBService, CBUUID,
};
use objc2_foundation::{NSArray, NSData, NSError, NSObject, NSObjectProtocol, NSString};

/// How long CoreBluetooth has to say whether Bluetooth is on and Neuron may use it.
const STARTING: Duration = Duration::from_secs(2);
/// How long a link takes to set up: connect, find the vendor service, turn its replies on.
const LINKING: Duration = Duration::from_secs(3);
/// How long a reply takes. OpenSnek waits 0.5 to 0.9 s; the Basilisk V3 Pro answered within 0.1 s.
const ANSWERING: Duration = Duration::from_secs(1);
/// The longest piece of a request's payload.
const PIECE: usize = 20;

/// What the delegate receives, for the device thread.
#[derive(Debug)]
enum Event {
    State,
    Connected(String),
    Failed(String, String),
    Services(String, Option<String>),
    Characteristics(String, Option<String>),
    Notifying(String, Option<String>),
    /// A notification on the replies characteristic.
    Reply(String, Vec<u8>),
    Written(String, Option<String>),
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and `Delegate` does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "NeuronBluetoothDelegate"]
    #[ivars = Mutex<Sender<Event>>]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl CBCentralManagerDelegate for Delegate {
        #[unsafe(method(centralManagerDidUpdateState:))]
        fn did_update_state(&self, _central: &CBCentralManager) {
            self.send(Event::State);
        }

        #[unsafe(method(centralManager:didConnectPeripheral:))]
        fn did_connect(&self, _central: &CBCentralManager, peripheral: &CBPeripheral) {
            self.send(Event::Connected(id(peripheral)));
        }

        #[unsafe(method(centralManager:didFailToConnectPeripheral:error:))]
        fn did_fail(&self, _central: &CBCentralManager, peripheral: &CBPeripheral, error: Option<&NSError>) {
            self.send(Event::Failed(id(peripheral), text(error).unwrap_or_default()));
        }
    }

    unsafe impl CBPeripheralDelegate for Delegate {
        #[unsafe(method(peripheral:didDiscoverServices:))]
        fn did_discover_services(&self, peripheral: &CBPeripheral, error: Option<&NSError>) {
            self.send(Event::Services(id(peripheral), text(error)));
        }

        #[unsafe(method(peripheral:didDiscoverCharacteristicsForService:error:))]
        fn did_discover_characteristics(
            &self,
            peripheral: &CBPeripheral,
            _service: &CBService,
            error: Option<&NSError>,
        ) {
            self.send(Event::Characteristics(id(peripheral), text(error)));
        }

        #[unsafe(method(peripheral:didUpdateNotificationStateForCharacteristic:error:))]
        fn did_update_notification_state(
            &self,
            peripheral: &CBPeripheral,
            _characteristic: &CBCharacteristic,
            error: Option<&NSError>,
        ) {
            self.send(Event::Notifying(id(peripheral), text(error)));
        }

        #[unsafe(method(peripheral:didUpdateValueForCharacteristic:error:))]
        fn did_update_value(&self, peripheral: &CBPeripheral, characteristic: &CBCharacteristic, _error: Option<&NSError>) {
            // SAFETY: plain getters of a live characteristic.
            let (uuid, value) = unsafe { (characteristic.UUID(), characteristic.value()) };
            if is(&uuid, ble::REPLIES) {
                self.send(Event::Reply(id(peripheral), value.map(|value| value.to_vec()).unwrap_or_default()));
            }
        }

        #[unsafe(method(peripheral:didWriteValueForCharacteristic:error:))]
        fn did_write_value(&self, peripheral: &CBPeripheral, _characteristic: &CBCharacteristic, error: Option<&NSError>) {
            self.send(Event::Written(id(peripheral), text(error)));
        }
    }
);

impl Delegate {
    fn new(events: Sender<Event>) -> Retained<Delegate> {
        let this = Self::alloc().set_ivars(Mutex::new(events));
        // SAFETY: NSObject's `init` on a freshly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    fn send(&self, event: Event) {
        if let Ok(events) = self.ivars().lock() {
            let _ = events.send(event);
        }
    }
}

/// The identifier CoreBluetooth gives `peripheral` on this Mac.
fn id(peripheral: &CBPeripheral) -> String {
    // SAFETY: plain getters of a live peripheral.
    unsafe { peripheral.identifier().UUIDString().to_string() }
}

fn text(error: Option<&NSError>) -> Option<String> {
    error.map(|error| error.localizedDescription().to_string())
}

fn uuid(text: &str) -> Retained<CBUUID> {
    // SAFETY: a well-formed UUID string.
    unsafe { CBUUID::UUIDWithString(&NSString::from_str(text)) }
}

/// The UUID of a service or a characteristic.
fn uuid_of(attribute: &CBAttribute) -> Retained<CBUUID> {
    // SAFETY: plain getter of a live attribute.
    unsafe { attribute.UUID() }
}

fn is(uuid: &CBUUID, text: &str) -> bool {
    // SAFETY: plain getter.
    unsafe { uuid.UUIDString() }.to_string().eq_ignore_ascii_case(text)
}

/// A peripheral set up for requests.
struct Link {
    peripheral: Retained<CBPeripheral>,
    requests: Retained<CBCharacteristic>,
}

/// Neuron's central on the Bluetooth link of Razer devices.
pub(crate) struct Bluetooth {
    manager: Retained<CBCentralManager>,
    delegate: Retained<Delegate>,
    _queue: DispatchRetained<DispatchQueue>,
    events: Receiver<Event>,
    links: HashMap<String, Link>,
    next: u8,
}

/// Bluetooth, started at its first use: the first time, macOS asks the user whether Neuron may use
/// it.
#[derive(Default)]
pub(crate) struct Lazy(Option<Bluetooth>);

impl BluetoothLink for Lazy {
    fn read(&mut self, name: &str, key: Key) -> Result<Vec<u8>, String> {
        self.0.get_or_insert_with(Bluetooth::start).ask(name, key, &[])
    }

    fn write(&mut self, name: &str, key: Key, payload: &[u8]) -> Result<(), String> {
        self.0.get_or_insert_with(Bluetooth::start).ask(name, key, payload).map(drop)
    }
}

impl Bluetooth {
    fn start() -> Bluetooth {
        let (sender, events) = mpsc::channel();
        let delegate = Delegate::new(sender);
        let queue = DispatchQueue::new("neuron.bluetooth", None);
        // SAFETY: the delegate and the queue outlive the manager, which `Bluetooth` holds with them.
        let manager = unsafe {
            CBCentralManager::initWithDelegate_queue(
                CBCentralManager::alloc(),
                Some(ProtocolObject::from_ref(&*delegate)),
                Some(&queue),
            )
        };
        Bluetooth { manager, delegate, _queue: queue, events, links: HashMap::new(), next: 0 }
    }

    /// Whether Bluetooth is on and Neuron may use it, once CoreBluetooth says, within `STARTING`.
    fn ready(&self) -> Result<(), String> {
        let until = Instant::now() + STARTING;
        loop {
            // SAFETY: plain getter.
            match unsafe { self.manager.state() } {
                CBManagerState::PoweredOn => return Ok(()),
                CBManagerState::Unauthorized => {
                    return Err(
                        "Neuron may not use Bluetooth (System Settings › Privacy & Security › Bluetooth)".into()
                    );
                }
                CBManagerState::PoweredOff => return Err("Bluetooth is off".into()),
                CBManagerState::Unsupported => return Err("this Mac has no Bluetooth Low Energy".into()),
                _ => {}
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() || self.events.recv_timeout(left).is_err() {
                return Err("Bluetooth did not start".into());
            }
        }
    }

    /// Sends a request for `key` with `payload` to the Razer device named `name` (`BSK V3 PRO`), and
    /// gathers its reply's payload.
    fn ask(&mut self, name: &str, key: Key, payload: &[u8]) -> Result<Vec<u8>, String> {
        self.ready()?;
        let peripheral = self.link(name)?;
        let result = self.exchange(&peripheral, key, payload);
        // A link that stopped answering is set up again next time.
        if result.is_err() {
            self.links.remove(&peripheral);
        }
        result.map_err(|e| format!("{name}, {:02x} {:02x}: {e}", key[0], key[1]))
    }

    /// The link to the connected peripheral named `name` that has Razer's vendor service, set up
    /// once. The HID device and the peripheral share their name; two of one model would too.
    fn link(&mut self, name: &str) -> Result<String, String> {
        let service = uuid(ble::SERVICE);
        // SAFETY: plain calls on live objects.
        let connected =
            unsafe { self.manager.retrieveConnectedPeripheralsWithServices(&NSArray::from_slice(&[&*service])) };
        let peripheral = (connected.iter())
            .find(|peripheral| unsafe { peripheral.name() }.is_some_and(|n| n.to_string() == name))
            .ok_or_else(|| format!("{name}: not connected over Bluetooth"))?;
        let key = id(&peripheral);
        if self.links.contains_key(&key) && unsafe { peripheral.state() } == CBPeripheralState::Connected {
            return Ok(key);
        }
        self.links.remove(&key);
        let until = Instant::now() + LINKING;
        // SAFETY: the delegate outlives the peripheral's use, held by `self`.
        unsafe {
            peripheral.setDelegate(Some(ProtocolObject::from_ref(&*self.delegate)));
            self.manager.connectPeripheral_options(&peripheral, None);
        }
        self.wait(until, |event| match event {
            Event::Connected(of) if *of == key => Some(Ok(())),
            Event::Failed(of, e) if *of == key => Some(Err(format!("{name}: {e}"))),
            _ => None,
        })?;
        unsafe { peripheral.discoverServices(Some(&NSArray::from_slice(&[&*service]))) };
        self.wait(until, |event| match event {
            Event::Services(of, e) if *of == key => Some(e.clone().map_or(Ok(()), Err)),
            _ => None,
        })?;
        let vendor = unsafe { peripheral.services() }
            .and_then(|services| services.iter().find(|s| is(&uuid_of(s), ble::SERVICE)))
            .ok_or_else(|| format!("{name}: no Razer service"))?;
        let wanted = NSArray::from_retained_slice(&[uuid(ble::REQUESTS), uuid(ble::REPLIES)]);
        unsafe { peripheral.discoverCharacteristics_forService(Some(&wanted), &vendor) };
        self.wait(until, |event| match event {
            Event::Characteristics(of, e) if *of == key => Some(e.clone().map_or(Ok(()), Err)),
            _ => None,
        })?;
        let characteristics = unsafe { vendor.characteristics() }.map(|c| c.to_vec()).unwrap_or_default();
        let find = |which: &str| characteristics.iter().find(|c| is(&uuid_of(c), which)).cloned();
        let (Some(requests), Some(replies)) = (find(ble::REQUESTS), find(ble::REPLIES)) else {
            return Err(format!("{name}: the Razer service lacks its characteristics"));
        };
        // Replies come only once notifications are on.
        unsafe { peripheral.setNotifyValue_forCharacteristic(true, &replies) };
        self.wait(until, |event| match event {
            Event::Notifying(of, e) if *of == key => Some(e.clone().map_or(Ok(()), Err)),
            _ => None,
        })?;
        self.links.insert(key.clone(), Link { peripheral, requests });
        Ok(key)
    }

    /// Sends the request: its header, then its payload in pieces; gathers the reply.
    fn exchange(&mut self, peripheral: &str, key: Key, payload: &[u8]) -> Result<Vec<u8>, String> {
        let len = u8::try_from(payload.len()).map_err(|_| "payload too long")?;
        // Ids from 0x30, above the one of the notification a connection starts with.
        self.next = if self.next < 0x30 || self.next == u8::MAX { 0x30 } else { self.next + 1 };
        let id = self.next;
        while self.events.try_recv().is_ok() {}
        let link = self.links.get(peripheral).ok_or("not linked")?;
        let header = ble::request(id, key, len);
        for piece in std::iter::once(&header[..]).chain(payload.chunks(PIECE)) {
            // SAFETY: plain call on live objects.
            unsafe {
                link.peripheral.writeValue_forCharacteristic_type(
                    &NSData::with_bytes(piece),
                    &link.requests,
                    CBCharacteristicWriteType::WithResponse,
                );
            }
        }
        let mut reply = Reply::new(id);
        self.wait(Instant::now() + ANSWERING, |event| match event {
            Event::Written(of, Some(e)) if of == peripheral => Some(Err(e.clone())),
            Event::Reply(of, bytes) if of == peripheral => {
                reply.take(bytes).map(|done| done.map_err(|status| format!("refused ({status:?})")))
            }
            _ => None,
        })
    }

    /// Waits until `done` makes something of an event, or until `until`.
    fn wait<T>(&self, until: Instant, mut done: impl FnMut(&Event) -> Option<Result<T, String>>) -> Result<T, String> {
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let event = self.events.recv_timeout(left).map_err(|_| "no answer over Bluetooth".to_string())?;
            if let Some(result) = done(&event) {
                return result;
            }
        }
    }
}
