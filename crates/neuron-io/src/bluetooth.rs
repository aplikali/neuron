//! Razer devices over Bluetooth Low Energy, through CoreBluetooth: their vendor GATT service
//! (`neuron_devices::razer::ble`), on the link macOS already holds for the device's HID.
//!
//! Only used from the Bluetooth thread (`razer_ble::BluetoothService`), which makes every
//! CoreBluetooth call. CoreBluetooth calls the delegate on a serial queue of its own; the delegate
//! only passes on what it receives, as owned values over a channel, and the Bluetooth thread waits
//! for it. One request at a time, as the protocol wants.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use dispatch2::{DispatchQueue, DispatchRetained};
use neuron_devices::razer::ble::{self, Key, Reply, Status};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::ProtocolObject;
use objc2::{AllocAnyThread, DefinedClass, Message, define_class, msg_send};
use objc2_core_bluetooth::{
    CBAttribute, CBCentralManager, CBCentralManagerDelegate, CBCharacteristic, CBCharacteristicWriteType,
    CBManagerState, CBPeripheral, CBPeripheralDelegate, CBPeripheralState, CBService, CBUUID,
};
use objc2_foundation::{NSArray, NSData, NSError, NSObject, NSObjectProtocol, NSString};

use crate::onboard;
use crate::razer_ble::BluetoothLink;

/// How long CoreBluetooth has to say whether Bluetooth is on and Neuron may use it.
const STARTING: Duration = Duration::from_secs(2);
/// How long a link takes to set up: connect, find the services, read the PnP ID, turn replies on.
const LINKING: Duration = Duration::from_secs(3);
/// How long a reply takes. OpenSnek waits 0.5 to 0.9 s; the Basilisk V3 Pro answered within 0.1 s.
const ANSWERING: Duration = Duration::from_secs(1);
/// The longest piece of a request's payload.
const PIECE: usize = 20;

/// The Device Information service, and its PnP ID: the device's vendor and product ids.
const DEVICE_INFORMATION: &str = "180A";
const PNP_ID: &str = "2A50";

/// What the delegate receives, for the Bluetooth thread. Peripherals are named by their
/// identifier.
#[derive(Debug)]
enum Event {
    State,
    Connected(String),
    Failed(String, String),
    Disconnected(String),
    Services(String, Option<String>),
    Characteristics(String, Option<String>),
    Notifying(String, Option<String>),
    /// A notification on the replies characteristic, or the error that came instead.
    Reply(String, Result<Vec<u8>, String>),
    /// The PnP ID read, or the error that came instead.
    Pnp(String, Result<Vec<u8>, String>),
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

        #[unsafe(method(centralManager:didDisconnectPeripheral:error:))]
        fn did_disconnect(&self, _central: &CBCentralManager, peripheral: &CBPeripheral, _error: Option<&NSError>) {
            self.send(Event::Disconnected(id(peripheral)));
        }
    }

    unsafe impl CBPeripheralDelegate for Delegate {
        #[unsafe(method(peripheral:didDiscoverServices:))]
        fn did_discover_services(&self, peripheral: &CBPeripheral, error: Option<&NSError>) {
            self.send(Event::Services(id(peripheral), text(error)));
        }

        #[unsafe(method(peripheral:didDiscoverCharacteristicsForService:error:))]
        fn did_discover_characteristics(&self, peripheral: &CBPeripheral, _service: &CBService, error: Option<&NSError>) {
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
        fn did_update_value(&self, peripheral: &CBPeripheral, characteristic: &CBCharacteristic, error: Option<&NSError>) {
            // The value only counts when the update did not fail: it may be the previous one.
            let value = || match text(error) {
                Some(e) => Err(e),
                // SAFETY: plain getter of a live characteristic.
                None => Ok(unsafe { characteristic.value() }.map(|value| value.to_vec()).unwrap_or_default()),
            };
            let uuid = uuid_of(characteristic);
            if is(&uuid, ble::REPLIES) {
                self.send(Event::Reply(id(peripheral), value()));
            } else if is(&uuid, PNP_ID) {
                self.send(Event::Pnp(id(peripheral), value()));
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
fn uuid_of(attribute: &CBAttribute) -> String {
    // SAFETY: plain getters of a live attribute.
    unsafe { attribute.UUID().UUIDString() }.to_string()
}

fn is(uuid: &str, text: &str) -> bool {
    uuid.eq_ignore_ascii_case(text)
}

/// A peripheral set up for requests.
struct Link {
    peripheral: Retained<CBPeripheral>,
    requests: Retained<CBCharacteristic>,
    /// The vendor and product ids its PnP ID gives.
    ids: (u16, u16),
}

/// Why an exchange failed: the device refused the request, which leaves the link as it is, or the
/// link failed, which is set up again next time.
enum Failure {
    Refused(Status),
    Link(String),
}

/// The reply to one request, as its notifications come.
struct Gathering<'a> {
    peripheral: &'a str,
    reply: Reply,
    answer: Option<Result<Vec<u8>, Status>>,
}

impl Gathering<'_> {
    /// Takes `event`: a reply's notification, or the acknowledgment of a write. A failure ends the
    /// exchange.
    fn take(&mut self, event: &Event, acknowledged: &mut bool) -> Option<Failure> {
        match event {
            Event::Written(of, error) if of == self.peripheral => match error {
                Some(e) => return Some(Failure::Link(e.clone())),
                None => *acknowledged = true,
            },
            Event::Reply(of, Ok(bytes)) if of == self.peripheral && self.answer.is_none() => {
                self.answer = self.reply.take(bytes);
            }
            Event::Reply(of, Err(e)) if of == self.peripheral => return Some(Failure::Link(e.clone())),
            Event::Disconnected(of) if of == self.peripheral => return Some(Failure::Link("disconnected".into())),
            _ => {}
        }
        None
    }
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
    fn peripheral(&mut self, device: &str) -> Result<String, String> {
        autoreleasepool(|_| {
            let bluetooth = self.0.get_or_insert_with(Bluetooth::start);
            bluetooth.ready()?;
            bluetooth.peripheral(device)
        })
    }

    fn read(&mut self, peripheral: &str, key: Key) -> Result<Vec<u8>, String> {
        autoreleasepool(|_| self.0.get_or_insert_with(Bluetooth::start).ask(peripheral, key, &[]))
    }

    fn write(&mut self, peripheral: &str, key: Key, payload: &[u8]) -> Result<(), String> {
        autoreleasepool(|_| self.0.get_or_insert_with(Bluetooth::start).ask(peripheral, key, payload).map(drop))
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

    /// Sends a request for `key` with `payload` to `peripheral`, as `peripheral` found it, and
    /// gathers its reply's payload. A peripheral no longer linked and connected is not linked
    /// again here: the device that answers for its ids now may be another one.
    fn ask(&mut self, peripheral: &str, key: Key, payload: &[u8]) -> Result<Vec<u8>, String> {
        let what = |e: String| format!("{:02x} {:02x}: {e}", key[0], key[1]);
        // SAFETY: plain getter.
        let connected = |link: &Link| unsafe { link.peripheral.state() } == CBPeripheralState::Connected;
        if !self.links.get(peripheral).is_some_and(connected) {
            self.links.remove(peripheral);
            return Err(what("disconnected".into()));
        }
        match self.exchange(peripheral, key, payload) {
            Ok(reply) => Ok(reply),
            Err(Failure::Refused(status)) => Err(what(format!("refused ({status:?})"))),
            Err(Failure::Link(e)) => {
                self.links.remove(peripheral);
                Err(what(e))
            }
        }
    }

    /// The peripheral of `device` (`068e:00ac`): the connected one with Razer's service whose PnP ID
    /// gives the same ids. Two of one model would share them: Neuron cannot tell which is which, so
    /// it asks neither.
    fn peripheral(&mut self, device: &str) -> Result<String, String> {
        let ids = onboard::ids(device)?;
        let service = uuid(ble::SERVICE);
        // SAFETY: plain call on a live manager.
        let connected =
            unsafe { self.manager.retrieveConnectedPeripheralsWithServices(&NSArray::from_slice(&[&*service])) };
        let mut found = Vec::new();
        for peripheral in connected.iter() {
            match self.link(&peripheral) {
                Ok(link) if self.links[&link].ids == ids => found.push(link),
                Ok(_) => {}
                // Another Razer device that fails to link is not this one, unless none other is.
                Err(e) => eprintln!("[bluetooth] {}: {e}", id(&peripheral)),
            }
        }
        match found.len() {
            1 => Ok(found.remove(0)),
            0 => Err(format!("{device}: not connected over Bluetooth")),
            n => Err(format!("{device}: {n} devices over Bluetooth have this id")),
        }
    }

    /// Sets up `peripheral` for requests, once: connects it, finds its services, reads its PnP ID,
    /// turns its replies on.
    fn link(&mut self, peripheral: &CBPeripheral) -> Result<String, String> {
        let key = id(peripheral);
        // SAFETY: plain getter.
        if self.links.contains_key(&key) && unsafe { peripheral.state() } == CBPeripheralState::Connected {
            return Ok(key);
        }
        self.links.remove(&key);
        let until = Instant::now() + LINKING;
        let gone = |of: &String| (*of == key).then(|| Err("disconnected".to_string()));
        // SAFETY: the delegate outlives the peripheral's use, held by `self`; plain calls on live
        // objects below.
        unsafe {
            peripheral.setDelegate(Some(ProtocolObject::from_ref(&*self.delegate)));
            self.manager.connectPeripheral_options(peripheral, None);
        }
        self.wait(until, |event| match event {
            Event::Connected(of) if *of == key => Some(Ok(())),
            Event::Failed(of, e) if *of == key => Some(Err(e.clone())),
            _ => None,
        })?;
        let (vendor, info) = (uuid(ble::SERVICE), uuid(DEVICE_INFORMATION));
        unsafe { peripheral.discoverServices(Some(&NSArray::from_slice(&[&*vendor, &*info]))) };
        self.wait(until, |event| match event {
            Event::Services(of, e) if *of == key => Some(e.clone().map_or(Ok(()), Err)),
            Event::Disconnected(of) => gone(of),
            _ => None,
        })?;
        let services = unsafe { peripheral.services() }.map(|services| services.to_vec()).unwrap_or_default();
        let service = |which: &str| services.iter().find(|s| is(&uuid_of(s), which)).cloned();
        let (Some(vendor_service), Some(info_service)) = (service(ble::SERVICE), service(DEVICE_INFORMATION)) else {
            return Err("no Razer service".into());
        };
        let wanted = NSArray::from_retained_slice(&[uuid(ble::REQUESTS), uuid(ble::REPLIES)]);
        let pnp_wanted = NSArray::from_retained_slice(&[uuid(PNP_ID)]);
        unsafe {
            peripheral.discoverCharacteristics_forService(Some(&wanted), &vendor_service);
            peripheral.discoverCharacteristics_forService(Some(&pnp_wanted), &info_service);
        }
        let mut left = 2;
        self.wait(until, |event| match event {
            Event::Characteristics(of, Some(e)) if *of == key => Some(Err(e.clone())),
            Event::Characteristics(of, None) if *of == key => {
                left -= 1;
                (left == 0).then_some(Ok(()))
            }
            Event::Disconnected(of) => gone(of),
            _ => None,
        })?;
        let of = |service: &CBService| unsafe { service.characteristics() }.map(|c| c.to_vec()).unwrap_or_default();
        let (vendor_characteristics, info_characteristics) = (of(&vendor_service), of(&info_service));
        let find =
            |list: &[Retained<CBCharacteristic>], which: &str| list.iter().find(|c| is(&uuid_of(c), which)).cloned();
        let (Some(requests), Some(replies), Some(pnp)) = (
            find(&vendor_characteristics, ble::REQUESTS),
            find(&vendor_characteristics, ble::REPLIES),
            find(&info_characteristics, PNP_ID),
        ) else {
            return Err("the Razer service lacks its characteristics".into());
        };
        unsafe { peripheral.readValueForCharacteristic(&pnp) };
        let pnp = self.wait(until, |event| match event {
            Event::Pnp(of, value) if *of == key => Some(value.clone()),
            Event::Disconnected(of) => gone(of).map(|e| e.map(|()| Vec::new())),
            _ => None,
        })?;
        let ids = ble::decode::pnp_id(&pnp).ok_or("unreadable PnP ID")?;
        // Replies come only once notifications are on.
        unsafe { peripheral.setNotifyValue_forCharacteristic(true, &replies) };
        self.wait(until, |event| match event {
            Event::Notifying(of, e) if *of == key => Some(e.clone().map_or(Ok(()), Err)),
            Event::Disconnected(of) => gone(of),
            _ => None,
        })?;
        self.links.insert(key.clone(), Link { peripheral: peripheral.retain(), requests, ids });
        Ok(key)
    }

    /// Sends the request, its header then its payload in pieces, each once the one before is
    /// acknowledged, and gathers the reply, which may start before the last acknowledgment.
    fn exchange(&mut self, peripheral: &str, key: Key, payload: &[u8]) -> Result<Vec<u8>, Failure> {
        let len = u8::try_from(payload.len()).map_err(|_| Failure::Link("payload too long".into()))?;
        // Ids from 0x30, above the one of the notification a connection starts with.
        self.next = if self.next < 0x30 || self.next == u8::MAX { 0x30 } else { self.next + 1 };
        let id = self.next;
        while self.events.try_recv().is_ok() {}
        let link = self.links.get(peripheral).ok_or_else(|| Failure::Link("not linked".into()))?;
        let (target, requests) = (link.peripheral.clone(), link.requests.clone());
        let header = ble::request(id, key, len);
        let mut gathering = Gathering { peripheral, reply: Reply::new(id), answer: None };
        let until = Instant::now() + ANSWERING;
        for piece in std::iter::once(&header[..]).chain(payload.chunks(PIECE)) {
            // SAFETY: plain call on live objects.
            unsafe {
                target.writeValue_forCharacteristic_type(
                    &NSData::with_bytes(piece),
                    &requests,
                    CBCharacteristicWriteType::WithResponse,
                );
            }
            let mut acknowledged = false;
            self.wait(until, |event| match gathering.take(event, &mut acknowledged) {
                Some(failure) => Some(Err(Some(failure))),
                None => acknowledged.then_some(Ok(())),
            })
            .map_err(|failure: Option<Failure>| failure.unwrap_or(Failure::Link("no acknowledgment".into())))?;
        }
        if gathering.answer.is_none() {
            let mut acknowledged = true;
            self.wait(until, |event| match gathering.take(event, &mut acknowledged) {
                Some(failure) => Some(Err(Some(failure))),
                None => gathering.answer.is_some().then_some(Ok(())),
            })
            .map_err(|failure: Option<Failure>| failure.unwrap_or(Failure::Link("no reply".into())))?;
        }
        match gathering.answer {
            Some(Ok(payload)) => Ok(payload),
            Some(Err(status)) => Err(Failure::Refused(status)),
            None => Err(Failure::Link("no reply".into())),
        }
    }

    /// Waits until `done` makes something of an event, or until `until`, which ends the wait with
    /// `E::timeout()`.
    fn wait<T, E: Timeout>(
        &self,
        until: Instant,
        mut done: impl FnMut(&Event) -> Option<Result<T, E>>,
    ) -> Result<T, E> {
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let event = self.events.recv_timeout(left).map_err(|_| E::timeout())?;
            if let Some(result) = done(&event) {
                return result;
            }
        }
    }
}

/// What a wait ends with when no event came in time.
trait Timeout {
    fn timeout() -> Self;
}

impl Timeout for String {
    fn timeout() -> String {
        "no answer over Bluetooth".into()
    }
}

/// Within an exchange: `None` for the timeout, which the exchange names.
impl Timeout for Option<Failure> {
    fn timeout() -> Option<Failure> {
        None
    }
}
