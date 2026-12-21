//! An explicit review captures both banks. Hold the same control interface
//! across the backup, writes and verification. Never replay raw effect data.
use super::*;
use crate::config::Config;
use neuron_devices::razer::brightness::{Led, decode_effect, fixed};
use serde::Serialize;

const CHANGED: &str = "La souris, la plaque ou l’éclairage a changé. Actualise avec ⌘R et vérifie à nouveau.";
const PARTIAL: &str = "Éclairage non confirmé. Certaines zones ont pu changer. Relis la souris avant de réessayer.";
type Call<'a> = dyn FnMut(Transfer) -> Option<Reply> + 'a;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveTarget {
    pub mouse: LightingTarget,
    pub profile: u8,
    pub plate: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct ZoneLight {
    pub level: u8,
    pub effect: [u8; 10],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LightingFrame {
    pub target: LiveTarget,
    pub live: Vec<ZoneLight>,
    pub stored: Vec<ZoneLight>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize)]
pub struct ZoneEdit {
    pub color: Option<[u8; 3]>,
    pub level: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LightingEdit {
    pub before: LightingFrame,
    pub changes: Vec<ZoneEdit>,
}

impl LiveTarget {
    fn leds(&self) -> Option<&'static [Led]> {
        use Led::*;
        let (pid, _) = self.mouse.route()?;
        if !(1..=5).contains(&self.profile) {
            return None;
        }
        match (pid, self.plate) {
            (BASILISK_V3_PRO_WIRELESS, None) if self.mouse.active == Some(self.profile) => Some(&[Wheel, Logo, Base]),
            (NAGA_V3_PRO, Some(12)) => Some(&[Wheel, Logo, Plate]),
            (NAGA_V3_PRO, Some(0 | 2 | 6)) => Some(&[Wheel, Logo]),
            _ => None,
        }
    }

    pub fn supported(&self) -> bool {
        self.leds().is_some()
    }

    pub fn matches(&self, d: &DeviceStatus) -> bool {
        self.supported()
            && self.mouse.matches(Some(&d.address()), Some(d))
            && d.naga_plate_buttons == self.plate
            && d.onboard
                .as_ref()
                .is_some_and(|o| o.slots == 5 && o.active == self.profile && o.profiles.contains(&self.profile))
    }

    fn identity(&self, call: &mut Call<'_>) -> Result<(), &'static str> {
        self.mouse.verify_serial(&call(Query::Serial.into()).ok_or(STALE)?)?;
        if call(Query::ActiveProfile.into()).ok_or(STALE)?.payload() != Some(&[self.profile][..]) {
            return Err(CHANGED);
        }
        if self.plate.is_some() && decode::naga_plate_buttons(&call(Query::Plate.into()).ok_or(STALE)?) != self.plate {
            return Err(CHANGED);
        }
        Ok(())
    }

    fn snapshot(&self, call: &mut Call<'_>) -> Result<LightingFrame, &'static str> {
        let leds = self.leds().ok_or(STALE)?;
        self.identity(call)?;
        let mut bank = |slot| -> Result<Vec<ZoneLight>, &'static str> {
            let mut zones = Vec::new();
            for led in leds {
                if *led == Led::Plate
                    && decode::naga_plate_buttons(&call(Query::Plate.into()).ok_or(STALE)?) != Some(12)
                {
                    return Err(CHANGED);
                }
                let level = call(led.level(slot)).ok_or(FAILED)?.args[2];
                let reply = call(led.effect(slot)).ok_or(FAILED)?;
                let effect = reply.args[2..12].try_into().unwrap();
                decode_effect(effect).ok_or(UNRECOGNIZED_EFFECT)?;
                zones.push(ZoneLight { level, effect });
            }
            Ok(zones)
        };
        let stored = bank(self.profile)?;
        let live = bank(0)?;
        self.identity(call)?;
        Ok(LightingFrame { target: self.clone(), stored, live })
    }

    pub(crate) fn read(&self, api: &HidApi) -> Result<LightingFrame, String> {
        let device = self.mouse.open(api)?;
        Ok(self.snapshot(&mut |q| exchange(&device, q))?)
    }
}

impl LightingEdit {
    fn steps(&self) -> Option<Vec<(usize, Transfer, ZoneLight)>> {
        let leds = self.before.target.leds()?;
        if [self.before.live.len(), self.before.stored.len(), self.changes.len()].iter().any(|&n| n != leds.len()) {
            return None;
        }
        // Only fixed colors have been verified on the live Naga bank.
        if self.before.target.plate.is_some() && self.changes.iter().any(|change| change.level.is_some()) {
            return None;
        }
        let mut steps = Vec::new();
        for (i, (&led, change)) in leds.iter().zip(&self.changes).enumerate() {
            let mut zone = self.before.live[i];
            if let Some(rgb) = change.color
                && zone.effect != fixed(rgb)
            {
                zone.effect = fixed(rgb);
                steps.push((i, led.set_color(rgb), zone));
            }
            if let Some(level) = change.level
                && level != zone.level
            {
                zone.level = level;
                steps.push((i, led.set_level(level), zone));
            }
        }
        (!steps.is_empty()).then_some(steps)
    }

    fn checked(&self, call: &mut Call<'_>, backup: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        let steps = self.steps().ok_or(CHANGED)?;
        let target = &self.before.target;
        let mut expected = self.before.clone();
        if target.snapshot(call)? != expected {
            return Err(CHANGED.into());
        }
        backup()?;
        for (n, (index, op, zone)) in steps.into_iter().enumerate() {
            let stale = if n == 0 { CHANGED } else { PARTIAL };
            if target.snapshot(call).map_err(|_| stale)? != expected {
                return Err(stale.into());
            }
            let accepted = call(op).is_some();
            expected.live[index] = zone;
            // Even a dropped acknowledgement can correspond to an applied write.
            if target.snapshot(call).map_err(|_| PARTIAL)? != expected || !accepted {
                return Err(PARTIAL.into());
            }
        }
        Ok(())
    }

    pub(crate) fn run(&self, api: &HidApi, config: &Config) -> Result<(), String> {
        let target = &self.before.target;
        let device = target.mouse.open(api)?;
        self.checked(&mut |q| exchange(&device, q), || {
            let ids: Vec<_> = target.leds().ok_or(STALE)?.iter().map(|l| *l as u8).collect();
            let body = serde_json::json!({"device":target.mouse.unit,"address":target.mouse.address,
                "active_profile":target.profile,"plate":target.plate,"zones":ids,
                "live":self.before.live,"stored":self.before.stored,"requested":self.changes});
            config
                .save_backup("razer-lighting", &body.to_string())
                .map(drop)
                .map_err(|e| format!("Sauvegarde de l’éclairage impossible. {e}"))
        })
    }
}

#[cfg(test)]
mod tests;
