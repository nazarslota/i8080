//! The front panel lights. [`Lights`] documents them.

use core::array;

use i8080::{MachineCycle, Status};

use super::backplane::OPEN_BUS;

/// The bit of A0 in a lit word; A15 sits at bit 15.
const ADDRESS_BIT: usize = 0;
/// The bit of D0 in a lit word; D7 sits at bit 23.
const DATA_BIT: usize = 16;
/// The bit of INTA, status bit 0, in a lit word; MEMR sits at bit 31.
const STATUS_BIT: usize = 24;
/// The bit of INTE in a lit word.
const INTE_BIT: usize = 32;
/// The bit of WAIT in a lit word.
const WAIT_BIT: usize = 33;
/// How many lights a lit word holds.
const LIGHT_COUNT: usize = 34;

/// How bright each front panel light glows, from 0.0 (off) to 1.0 (on).
/// Get them with [`FrontPanel::lights`](crate::FrontPanel::lights).
///
/// The lights show the bus. A running CPU changes it on every machine cycle,
/// faster than your eye follows, so a light glows as bright as the share of
/// cycles that lit it since you last read the lights. Read them once per
/// frame. A stopped CPU waits on the fetch at `PC`, and the lights show that
/// cycle at full brightness:
///
/// ```
/// # use altair::{Altair, cards::Ram};
/// # let mut altair = Altair::builder().plug(Ram::new(0x0000..=0xFFFF)?).build();
/// let mut panel = altair.front_panel();
/// panel.toggle_in(0x2000, &[0x3E]); // MVI A
/// panel.set_switches(0x2000);
/// panel.examine();
///
/// let lights = panel.lights();
///
/// assert_eq!(lights.address[13], 1.0); // A13: 2000H
/// assert_eq!(lights.data, [0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0]); // 3EH, D0 first
/// assert_eq!(lights.status[5], 1.0); // M1, bit 5 of the status byte
/// assert_eq!(lights.wait, 1.0);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// Each machine cycle counts the same, whatever its clock states. A cycle
/// that moves no byte, such as the one after `HLT`, shows `FFH` on the data
/// lights: no card drives the data lines. PROT and HLDA stay off, since the
/// emulator has no memory protection and no DMA.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lights {
    /// A0 to A15: `address[0]` is A0.
    pub address: [f32; 16],
    /// D0 to D7: `data[0]` is D0.
    pub data: [f32; 8],
    /// The status lights by bit of the [`Status`] byte: `status[0]` is INT
    /// ([`Status::INTA_BIT`]), `status[7]` is MEMR ([`Status::MEMR_BIT`]).
    pub status: [f32; 8],
    /// INTE: interrupts are on.
    pub inte: f32,
    /// WAIT: the CPU waits, after STOP or `HLT`.
    pub wait: f32,
}

/// Counts the machine cycles that lit each light, between two reads of the
/// lights.
pub(crate) struct Lamps {
    /// For each light, the cycles that lit it.
    lit: [u64; LIGHT_COUNT],
    /// The cycles counted.
    cycles: u64,
    /// The lights of the latest cycle, one bit per light.
    latest: u64,
}

impl Default for Lamps {
    fn default() -> Self {
        Self {
            lit: [0; LIGHT_COUNT],
            cycles: 0,
            latest: 0,
        }
    }
}

impl Lamps {
    /// Counts the cycles of one step, with INTE as it was before the step.
    /// A halted CPU runs no cycle and stays in the latest one, so an empty
    /// list counts that cycle again.
    pub(crate) fn count(&mut self, cycles: &[MachineCycle], inte: bool) {
        if cycles.is_empty() {
            self.add(self.latest);
        }
        for cycle in cycles {
            self.latest = lit(cycle, inte);
            self.add(self.latest);
        }
    }

    /// Stops counting: the CPU waits, and the lights show one cycle steady.
    /// `cycle` is the fetch the CPU waits on, or `None` for the latest
    /// cycle, the one after `HLT`.
    pub(crate) fn hold(&mut self, cycle: Option<&MachineCycle>, inte: bool) {
        if let Some(cycle) = cycle {
            self.latest = lit(cycle, inte) | (1 << WAIT_BIT);
        }
        self.lit = [0; LIGHT_COUNT];
        self.cycles = 0;
    }

    /// Returns how bright each light glows over the cycles counted since
    /// the last call, and starts counting anew. With no cycles counted, the
    /// lights show the latest cycle.
    pub(crate) fn take(&mut self) -> Lights {
        let level = |bit: usize| -> f32 {
            if self.cycles == 0 {
                ((self.latest >> bit) & 1) as f32
            } else {
                self.lit
                    .get(bit)
                    .map_or(0.0, |&lit| lit as f32 / self.cycles as f32)
            }
        };
        let lights = Lights {
            address: array::from_fn(|bit| level(ADDRESS_BIT + bit)),
            data: array::from_fn(|bit| level(DATA_BIT + bit)),
            status: array::from_fn(|bit| level(STATUS_BIT + bit)),
            inte: level(INTE_BIT),
            wait: level(WAIT_BIT),
        };
        self.lit = [0; LIGHT_COUNT];
        self.cycles = 0;
        lights
    }

    /// Adds one cycle with the lights in `lit` on.
    fn add(&mut self, lit: u64) {
        let mut rest = lit;
        while rest != 0 {
            if let Some(count) = self.lit.get_mut(rest.trailing_zeros() as usize) {
                *count += 1;
            }
            rest &= rest - 1;
        }
        self.cycles += 1;
    }
}

/// The lights `cycle` turns on, one bit per light.
fn lit(cycle: &MachineCycle, inte: bool) -> u64 {
    let data = cycle.data.unwrap_or(OPEN_BUS);
    let wait = cycle.status == Status::HALT_ACKNOWLEDGE;
    (u64::from(cycle.address) << ADDRESS_BIT)
        | (u64::from(data) << DATA_BIT)
        | (u64::from(cycle.status.to_byte()) << STATUS_BIT)
        | (u64::from(inte) << INTE_BIT)
        | (u64::from(wait) << WAIT_BIT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cycle(status: Status, address: u16, data: Option<u8>) -> MachineCycle {
        MachineCycle {
            status,
            address,
            data,
        }
    }

    #[test]
    fn no_cycles_show_latest_cycle() {
        let mut lamps = Lamps::default();
        lamps.count(&[cycle(Status::MEMORY_WRITE, 0x8001, Some(0x80))], true);
        lamps.take();

        let lights = lamps.take();

        assert_eq!(lights.address[0], 1.0);
        assert_eq!(lights.address[15], 1.0);
        assert_eq!(lights.address[1], 0.0);
        assert_eq!(lights.data[7], 1.0);
        assert_eq!(lights.status, [0.0; 8]); // 00H: a write
        assert_eq!(lights.inte, 1.0);
        assert_eq!(lights.wait, 0.0);
    }

    #[test]
    fn brightness_is_share_of_cycles() {
        let mut lamps = Lamps::default();
        let cycles = [
            cycle(Status::INSTRUCTION_FETCH, 0x0001, Some(0x00)),
            cycle(Status::MEMORY_READ, 0x0000, Some(0x00)),
            cycle(Status::MEMORY_READ, 0x0000, Some(0x00)),
            cycle(Status::MEMORY_READ, 0x0000, Some(0x00)),
        ];

        lamps.count(&cycles, false);

        let lights = lamps.take();
        assert_eq!(lights.address[0], 0.25);
        assert_eq!(lights.status[5], 0.25); // M1
        assert_eq!(lights.status[7], 1.0); // MEMR
    }

    #[test]
    fn cycle_without_data_shows_open_bus() {
        let mut lamps = Lamps::default();

        lamps.count(&[cycle(Status::HALT_ACKNOWLEDGE, 0x0001, None)], false);

        let lights = lamps.take();
        assert_eq!(lights.data, [1.0; 8]);
        assert_eq!(lights.wait, 1.0);
    }

    #[test]
    fn empty_step_counts_latest_cycle_again() {
        let mut lamps = Lamps::default();
        let cycles = [
            cycle(Status::INSTRUCTION_FETCH, 0x0000, Some(0x76)),
            cycle(Status::HALT_ACKNOWLEDGE, 0x0001, None),
        ];
        lamps.count(&cycles, false);

        lamps.count(&[], false);
        lamps.count(&[], false);

        assert_eq!(lamps.take().wait, 0.75);
    }

    #[test]
    fn hold_forgets_counted_cycles() {
        let mut lamps = Lamps::default();
        lamps.count(&[cycle(Status::OUTPUT_WRITE, 0x1010, Some(0x41))], false);

        lamps.hold(
            Some(&cycle(Status::INSTRUCTION_FETCH, 0x0002, Some(0x76))),
            false,
        );

        let lights = lamps.take();
        assert_eq!(lights.address[4], 0.0); // 1010H is gone
        assert_eq!(lights.address[1], 1.0); // 0002H
        assert_eq!(lights.status[5], 1.0); // M1
        assert_eq!(lights.wait, 1.0);
    }
}
