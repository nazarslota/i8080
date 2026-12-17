//! One bus cycle of the CPU. [`MachineCycle`] documents it.

use crate::Status;

/// The most machine cycles one instruction takes: `CALL`, `SHLD`, `LHLD`
/// and `XTHL` take five.
const MAX_MACHINE_CYCLES: usize = 5;

/// One machine cycle: the CPU moves one byte over the bus, or none after
/// `HLT`.
///
/// The 8080 splits each instruction into one to five machine cycles. Each
/// starts with a [`Status`] byte that says what the cycle does, then puts
/// an address on the bus and moves a byte. A front panel lights its lamps
/// from these three values. [`Cpu::machine_cycles`](crate::Cpu::machine_cycles)
/// returns the cycles of the last step:
///
/// ```
/// use i8080::{Bus, Cpu, MachineCycle, Status, Unconnected};
///
/// let mut bus = Bus { memory: [0u8; 0x10000], io: Unconnected };
/// bus.memory[..2].copy_from_slice(&[0x3E, 0x41]); // MVI A,41H
/// let mut cpu = Cpu::new();
///
/// cpu.step(&mut bus);
///
/// assert_eq!(
///     cpu.machine_cycles(),
///     [
///         MachineCycle { status: Status::INSTRUCTION_FETCH, address: 0x0000, data: Some(0x3E) },
///         MachineCycle { status: Status::MEMORY_READ, address: 0x0001, data: Some(0x41) },
///     ]
/// );
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MachineCycle {
    /// What the cycle does.
    pub status: Status,
    /// The address on the bus. `IN` and `OUT` put the port on both halves,
    /// so port `10H` gives `1010H`.
    pub address: u16,
    /// The byte the cycle reads or writes. `None` after `HLT`, when the CPU
    /// moves no byte.
    pub data: Option<u8>,
}

/// The machine cycles of one step, oldest first.
#[derive(Clone, Debug)]
pub(crate) struct MachineCycles {
    cycles: [MachineCycle; MAX_MACHINE_CYCLES],
    len: usize,
}

impl MachineCycles {
    /// Forgets the cycles of the previous step.
    pub(crate) fn clear(&mut self) {
        self.len = 0;
    }

    /// Adds a cycle. The decoder reads at most three bytes and the longest
    /// instruction writes two more, so five cycles always fit.
    pub(crate) fn push(&mut self, cycle: MachineCycle) {
        if let Some(slot) = self.cycles.get_mut(self.len) {
            *slot = cycle;
            self.len += 1;
        }
    }

    /// The cycles added since the last [`clear`](Self::clear).
    pub(crate) fn as_slice(&self) -> &[MachineCycle] {
        self.cycles.get(..self.len).unwrap_or_default()
    }
}

impl Default for MachineCycles {
    fn default() -> Self {
        let unused = MachineCycle {
            status: Status::MEMORY_READ,
            address: 0x0000,
            data: None,
        };
        Self {
            cycles: [unused; MAX_MACHINE_CYCLES],
            len: 0,
        }
    }
}
