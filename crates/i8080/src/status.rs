//! The status byte. [`Status`] documents it.

/// The status byte the 8080 puts on the data bus at the start of each
/// machine cycle, during SYNC. It tells memory, devices and a front panel
/// what the cycle does.
///
/// ```text
///   bit  7     6    5   4    3     2      1    0
///        MEMR  INP  M1  OUT  HLTA  STACK  WO   INTA
/// ```
///
/// `WO` is active low: 0 means the cycle writes memory or a port. Each
/// [`MachineCycle`](crate::MachineCycle) that
/// [`Cpu::machine_cycles`](crate::Cpu::machine_cycles) returns carries one:
///
/// ```
/// use i8080::Status;
///
/// let fetch = Status::INSTRUCTION_FETCH;
///
/// assert_eq!(fetch.to_byte(), 0xA2);
/// assert_ne!(fetch.to_byte() & Status::M1_BIT, 0); // the first byte of an instruction
/// assert_ne!(fetch.to_byte() & Status::WO_BIT, 0); // a read: WO is high
/// ```
///
/// Table 2-1 of the [Intel 8080 Microcomputer Systems User's Manual]
/// (page 2-6) defines the bits and the ten status words.
///
/// [Intel 8080 Microcomputer Systems User's Manual]: https://bitsavers.org/components/intel/MCS80/98-153B_Intel_8080_Microcomputer_Systems_Users_Manual_197509.pdf
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status(u8);

impl Status {
    /// `INTA`: the CPU acknowledges an interrupt, and the device puts an
    /// instruction on the data bus.
    pub const INTA_BIT: u8 = 0x01;
    /// `WO`, active low: 1 for a read or an input, 0 for a write or an
    /// output.
    pub const WO_BIT: u8 = 0x02;
    /// `STACK`: the address bus holds the stack pointer.
    pub const STACK_BIT: u8 = 0x04;
    /// `HLTA`: the CPU acknowledges `HLT`.
    pub const HLTA_BIT: u8 = 0x08;
    /// `OUT`: the address bus holds a port, and the data bus the byte to
    /// write.
    pub const OUT_BIT: u8 = 0x10;
    /// `M1`: the CPU fetches the first byte of an instruction.
    pub const M1_BIT: u8 = 0x20;
    /// `INP`: the address bus holds a port, and the device puts its byte on
    /// the data bus.
    pub const INP_BIT: u8 = 0x40;
    /// `MEMR`: the cycle reads memory.
    pub const MEMR_BIT: u8 = 0x80;

    /// The fetch of an opcode, the first byte of an instruction.
    pub const INSTRUCTION_FETCH: Self = Self(Self::MEMR_BIT | Self::M1_BIT | Self::WO_BIT);
    /// A read of an operand or a data byte.
    pub const MEMORY_READ: Self = Self(Self::MEMR_BIT | Self::WO_BIT);
    /// A write of a data byte.
    pub const MEMORY_WRITE: Self = Self(0);
    /// A read from the stack: `POP`, `RET`, `XTHL`.
    pub const STACK_READ: Self = Self(Self::MEMR_BIT | Self::STACK_BIT | Self::WO_BIT);
    /// A write to the stack: `PUSH`, `CALL`, `RST`, `XTHL`.
    pub const STACK_WRITE: Self = Self(Self::STACK_BIT);
    /// The read from a port during `IN`.
    pub const INPUT_READ: Self = Self(Self::INP_BIT | Self::WO_BIT);
    /// The write to a port during `OUT`.
    pub const OUTPUT_WRITE: Self = Self(Self::OUT_BIT);
    /// The fetch of an opcode from an interrupting device.
    pub const INTERRUPT_ACKNOWLEDGE: Self = Self(Self::M1_BIT | Self::WO_BIT | Self::INTA_BIT);
    /// The cycle after `HLT`: the CPU stops until an interrupt.
    pub const HALT_ACKNOWLEDGE: Self = Self(Self::MEMR_BIT | Self::HLTA_BIT | Self::WO_BIT);
    /// The fetch of an opcode from an interrupting device that wakes the CPU
    /// from `HLT`.
    pub const INTERRUPT_ACKNOWLEDGE_WHILE_HALT: Self =
        Self(Self::M1_BIT | Self::HLTA_BIT | Self::WO_BIT | Self::INTA_BIT);

    /// Returns the byte as the data bus carries it. See [`Status`] for an
    /// example.
    pub const fn to_byte(self) -> u8 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_words_match_intel_table() {
        let words = [
            Status::INSTRUCTION_FETCH,
            Status::MEMORY_READ,
            Status::MEMORY_WRITE,
            Status::STACK_READ,
            Status::STACK_WRITE,
            Status::INPUT_READ,
            Status::OUTPUT_WRITE,
            Status::INTERRUPT_ACKNOWLEDGE,
            Status::HALT_ACKNOWLEDGE,
            Status::INTERRUPT_ACKNOWLEDGE_WHILE_HALT,
        ];

        let bytes = words.map(Status::to_byte);

        // Table 2-1, status words 1 to 10
        assert_eq!(
            bytes,
            [0xA2, 0x82, 0x00, 0x86, 0x04, 0x42, 0x10, 0x23, 0x8A, 0x2B]
        );
    }
}
