//! The machine: [`Altair`] and the builder that assembles it.

use i8080::{Cpu, IoBus, MemoryBus, Registers, TraceLine};

mod backplane;
mod front_panel;
mod lights;

pub use backplane::Backplane;
pub use front_panel::FrontPanel;
pub use lights::Lights;

use crate::cards::Card;
use lights::Lamps;

/// The port where a program reads the sense switches, the upper eight front
/// panel switches.
const SENSE_SWITCHES_PORT: u8 = 0xFF;
/// With no vectored interrupt controller, the open data bus supplies RST 7.
const INTERRUPT_OPCODE: u8 = 0xFF;

/// An Altair 8800: the CPU, the front panel and the cards you plug in.
///
/// You assemble the machine with [`Altair::builder`] and operate it through
/// its [`FrontPanel`], as an Altair owner did:
///
/// ```
/// use altair::Altair;
/// use altair::cards::{Ram, Sio2, Terminal};
///
/// /// A terminal that prints to the standard output and has no keyboard.
/// struct Screen;
///
/// impl Terminal for Screen {
///     fn receive(&mut self) -> Option<u8> {
///         None
///     }
///
///     fn send(&mut self, byte: u8) {
///         print!("{}", char::from(byte));
///     }
/// }
///
/// let mut altair = Altair::builder()
///     .plug(Ram::new(0x0000..=0xFFFF)?)
///     .plug(Sio2::new(Screen))
///     .build();
///
/// // 0000H  3EH 41H  MVI A,41H
/// // 0002H  D3H 11H  OUT 11H    prints A
/// // 0004H  76H      HLT
/// let mut panel = altair.front_panel();
/// panel.toggle_in(0x0000, &[0x3E, 0x41, 0xD3, 0x11, 0x76]);
/// panel.set_switches(0x0000);
/// panel.examine();
/// panel.run();
///
/// while !altair.is_halted() {
///     altair.step();
/// }
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub struct Altair {
    cpu: Cpu,
    backplane: Backplane,
    /// The 16 front panel switches A0 to A15, a 1 bit for a switch up.
    switches: u16,
    /// `true` after RUN, `false` after STOP.
    running: bool,
    /// The cycles that lit each front panel light since the last read.
    lamps: Lamps,
}

impl Altair {
    /// The clock frequency of the 88-CPU card: it runs the 8080 at 2 MHz,
    /// 2 million cycles per second.
    pub const CLOCK_HZ: u64 = 2_000_000;

    /// Starts an Altair with the CPU card in place and the other slots
    /// empty.
    ///
    /// ```
    /// let altair = altair::Altair::builder().build(); // the CPU card alone
    ///
    /// assert!(!altair.is_running());
    /// ```
    pub fn builder() -> AltairBuilder {
        AltairBuilder {
            backplane: Backplane::new(),
        }
    }

    /// Returns the front panel, the switches you operate the machine with.
    ///
    /// ```
    /// # let mut altair = altair::Altair::builder().plug(altair::cards::Ram::new(0x0000..=0xFFFF)?).build();
    /// let mut panel = altair.front_panel();
    /// panel.set_switches(0x2000);
    ///
    /// assert_eq!(panel.examine(), 0x00); // the byte at 2000H
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn front_panel(&mut self) -> FrontPanel<'_> {
        FrontPanel::new(self)
    }

    /// Executes one instruction and returns how many clock cycles it took.
    ///
    /// Before fetching from memory, it samples the cards' PINT requests.
    /// The CPU accepts a request as `RST 7` when INTE and the `EI` delay
    /// allow it, including during `HLT`. The handler starts at `0038H`.
    ///
    /// `step` executes whether the front panel says RUN or STOP: you decide
    /// when to call it. Check [`is_running`](Altair::is_running) first to
    /// follow the panel.
    ///
    /// ```
    /// # let mut altair = altair::Altair::builder().plug(altair::cards::Ram::new(0x0000..=0xFFFF)?).build();
    /// altair.front_panel().toggle_in(0x0000, &[0x3E, 0x41]); // MVI A,41H
    /// altair.front_panel().reset();
    ///
    /// assert_eq!(altair.step(), 7); // MVI takes 7 cycles
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn step(&mut self) -> u32 {
        let (cycles, _) = self.step_and_trace(false);
        cycles
    }

    /// Executes one instruction as [`step`](Altair::step) does, and returns
    /// its cycles and its line for an execution trace.
    ///
    /// The line shows the registers before the instruction. For an accepted
    /// interrupt it shows `RST 7`, the instruction the open bus supplies. A
    /// CPU that waits in `HLT` executes nothing and returns no line.
    ///
    /// ```
    /// # let mut altair = altair::Altair::builder().plug(altair::cards::Ram::new(0x0000..=0xFFFF)?).build();
    /// altair.front_panel().toggle_in(0x0000, &[0x3E, 0x41, 0x76]); // MVI A,41H; HLT
    /// altair.front_panel().reset();
    ///
    /// let (cycles, line) = altair.trace_step();
    /// altair.trace_step(); // HLT
    /// let (_, waiting) = altair.trace_step();
    ///
    /// assert_eq!(cycles, 7);
    /// assert!(line.unwrap().to_string().starts_with("0000  3E 41     MVI A,41H"));
    /// assert_eq!(waiting, None);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn trace_step(&mut self) -> (u32, Option<TraceLine>) {
        self.step_and_trace(true)
    }

    /// Executes one instruction, and with `trace` set, decodes it for a
    /// trace line before the CPU runs it.
    fn step_and_trace(&mut self, trace: bool) -> (u32, Option<TraceLine>) {
        let interrupt_pending = self.backplane.interrupt_pending();
        let registers = self.cpu.registers;
        let inte = self.cpu.interrupts_enabled();
        let [sense_switches, _] = self.switches.to_be_bytes();
        let mut bus = MachineBus {
            backplane: &mut self.backplane,
            sense_switches,
        };
        let (cycles, line) = if interrupt_pending
            && let Some(cycles) = self.cpu.interrupt(&mut bus, || INTERRUPT_OPCODE)
        {
            let line = trace.then(|| TraceLine::new(registers, |_| INTERRUPT_OPCODE));
            (cycles, line)
        } else {
            let line = (trace && !self.cpu.is_halted())
                .then(|| TraceLine::new(registers, |address| bus.read(address)));
            (self.cpu.step(&mut bus), line)
        };
        self.lamps.count(self.cpu.machine_cycles(), inte);
        (cycles, line)
    }

    /// Returns the CPU's interrupt enable (INTE).
    ///
    /// A halted CPU with INTE set can wake on a card's request. After `EI`,
    /// the CPU must finish one more instruction before it accepts a request.
    ///
    /// ```
    /// # let mut altair = altair::Altair::builder().plug(altair::cards::Ram::new(0x0000..=0xFFFF)?).build();
    /// altair.front_panel().toggle_in(0x0000, &[0xFB]); // EI
    /// altair.front_panel().reset();
    ///
    /// altair.step();
    ///
    /// assert!(altair.interrupts_enabled());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn interrupts_enabled(&self) -> bool {
        self.cpu.interrupts_enabled()
    }

    /// Returns `true` after RUN on the front panel, `false` after STOP.
    /// [`FrontPanel::run`] shows an example.
    pub const fn is_running(&self) -> bool {
        self.running
    }

    /// Returns `true` after a `HLT` instruction stopped the CPU.
    ///
    /// ```
    /// # let mut altair = altair::Altair::builder().plug(altair::cards::Ram::new(0x0000..=0xFFFF)?).build();
    /// altair.front_panel().toggle_in(0x0000, &[0x76]); // HLT
    /// altair.front_panel().reset();
    ///
    /// altair.step();
    ///
    /// assert!(altair.is_halted());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn is_halted(&self) -> bool {
        self.cpu.is_halted()
    }

    /// Returns the CPU's registers, for a debugger or a trace. The front
    /// panel lights show only `PC` and the byte there.
    ///
    /// ```
    /// # let mut altair = altair::Altair::builder().plug(altair::cards::Ram::new(0x0000..=0xFFFF)?).build();
    /// altair.front_panel().toggle_in(0x0000, &[0x3E, 0x41]); // MVI A,41H
    /// altair.front_panel().reset();
    ///
    /// altair.step();
    ///
    /// assert_eq!(altair.registers().a, 0x41);
    /// assert_eq!(altair.registers().pc, 0x0002);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub const fn registers(&self) -> &Registers {
        &self.cpu.registers
    }

    /// Reads the byte at `address` and leaves `PC` where it is.
    ///
    /// EXAMINE on the front panel moves `PC`, so a debugger or a trace reads
    /// memory here instead. Memory cards answer reads with no side effects,
    /// and an address no card claims reads `FFH`.
    ///
    /// ```
    /// # let mut altair = altair::Altair::builder().plug(altair::cards::Ram::new(0x0000..=0x0FFF)?).build();
    /// altair.front_panel().toggle_in(0x0100, &[0x76]); // HLT
    /// altair.front_panel().reset();
    ///
    /// assert_eq!(altair.peek(0x0100), 0x76);
    /// assert_eq!(altair.peek(0x2000), 0xFF); // no card claims 2000H
    /// assert_eq!(altair.registers().pc, 0x0000);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn peek(&mut self, address: u16) -> u8 {
        self.backplane.read(address)
    }
}

/// Collects the cards for an [`Altair`], slot by slot.
pub struct AltairBuilder {
    backplane: Backplane,
}

impl AltairBuilder {
    /// Plugs `card` into the next free slot.
    ///
    /// ```
    /// use altair::Altair;
    /// use altair::cards::Ram;
    ///
    /// let mut altair = Altair::builder().plug(Ram::new(0x0000..=0x0FFF)?).build(); // 4 KB
    /// let mut panel = altair.front_panel();
    /// panel.set_switches(0x2000);
    ///
    /// assert_eq!(panel.examine(), 0xFF); // no card answers at 2000H
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn plug(mut self, card: impl Card + 'static) -> Self {
        self.backplane.plug(card);
        self
    }

    /// Builds the machine: every switch down, the CPU stopped, `PC` at 0000H.
    /// [`AltairBuilder::plug`] shows an example.
    pub fn build(self) -> Altair {
        Altair {
            cpu: Cpu::new(),
            backplane: self.backplane,
            switches: 0x0000,
            running: false,
            lamps: Lamps::default(),
        }
    }
}

/// The bus the CPU sees: the backplane, plus the front panel, which answers
/// `IN 0FFH` with the sense switches. The panel sits outside the slots, so
/// the machine wires it in here.
struct MachineBus<'a> {
    backplane: &'a mut Backplane,
    sense_switches: u8,
}

impl MemoryBus for MachineBus<'_> {
    fn read(&mut self, addr: u16) -> u8 {
        self.backplane.read(addr)
    }

    fn write(&mut self, addr: u16, value: u8) {
        self.backplane.write(addr, value);
    }
}

impl IoBus for MachineBus<'_> {
    fn input(&mut self, port: u8) -> u8 {
        if port == SENSE_SWITCHES_PORT {
            self.sense_switches
        } else {
            self.backplane.input(port)
        }
    }

    fn output(&mut self, port: u8, value: u8) {
        self.backplane.output(port, value);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;

    use super::*;
    use crate::cards::{Ram, Sio2, Terminal};

    /// A terminal that records what the machine sends. The test keeps a
    /// second handle to the screen, because the machine owns the terminal.
    struct SharedScreen(Rc<RefCell<Vec<u8>>>);

    impl Terminal for SharedScreen {
        fn receive(&mut self) -> Option<u8> {
            None
        }

        fn send(&mut self, byte: u8) {
            self.0.borrow_mut().push(byte);
        }
    }

    /// A keyboard the test can feed after the CPU halts.
    struct SharedKeyboard(Rc<RefCell<VecDeque<u8>>>);

    impl Terminal for SharedKeyboard {
        fn receive(&mut self) -> Option<u8> {
            self.0.borrow_mut().pop_front()
        }

        fn send(&mut self, _byte: u8) {}
    }

    /// Builds an Altair with a keyboard and an interrupt-driven input program.
    fn altair_with_keyboard() -> (Altair, Rc<RefCell<VecDeque<u8>>>) {
        let keys = Rc::new(RefCell::new(VecDeque::new()));
        let mut altair = Altair::builder()
            .plug(Ram::new(0x0000..=0xFFFF).expect("the full address range is valid"))
            .plug(Sio2::new(SharedKeyboard(Rc::clone(&keys))))
            .build();
        // 0100H: LXI SP,F000H; MVI A,95H; OUT 10H; EI; HLT; MVI B,42H; DI; HLT
        toggle_in(
            &mut altair,
            0x0100,
            &[
                0x31, 0x00, 0xF0, 0x3E, 0x95, 0xD3, 0x10, 0xFB, 0x76, 0x06, 0x42, 0xF3, 0x76,
            ],
        );
        // 0038H: IN 11H; STA 2000H; EI; RET
        toggle_in(
            &mut altair,
            0x0038,
            &[0xDB, 0x11, 0x32, 0x00, 0x20, 0xFB, 0xC9],
        );
        altair.cpu.registers.pc = 0x0100;
        (altair, keys)
    }

    /// Builds an Altair with two 32 KB memory cards and an 88-2SIO wired to
    /// a screen the test can read.
    fn altair_with_screen() -> (Altair, Rc<RefCell<Vec<u8>>>) {
        let screen = Rc::new(RefCell::new(Vec::new()));
        let altair = Altair::builder()
            .plug(Ram::new(0x0000..=0x7FFF).unwrap())
            .plug(Ram::new(0x8000..=0xFFFF).unwrap())
            .plug(Sio2::new(SharedScreen(Rc::clone(&screen))))
            .build();
        (altair, screen)
    }

    /// Toggles `bytes` in from `address` up, then examines 0000H, so the CPU
    /// starts there.
    fn toggle_in(altair: &mut Altair, address: u16, bytes: &[u8]) {
        let mut panel = altair.front_panel();
        panel.toggle_in(address, bytes);
        panel.set_switches(0x0000);
        panel.examine();
    }

    fn run_until_halted(altair: &mut Altair) {
        while !altair.is_halted() {
            altair.step();
        }
    }

    #[test]
    fn build_stops_cpu_at_0000h() {
        let (altair, _) = altair_with_screen();

        assert!(!altair.is_running());
        assert_eq!(altair.cpu.registers.pc, 0x0000);
    }

    #[test]
    fn runs_program_that_prints_to_terminal() {
        let (mut altair, screen) = altair_with_screen();
        // MVI A,41H; OUT 11H; MVI A,42H; OUT 11H; HLT
        toggle_in(
            &mut altair,
            0x0000,
            &[0x3E, 0x41, 0xD3, 0x11, 0x3E, 0x42, 0xD3, 0x11, 0x76],
        );

        run_until_halted(&mut altair);

        assert_eq!(*screen.borrow(), b"AB");
    }

    #[test]
    fn serial_interrupt_wakes_hlt_and_returns_to_program() {
        let (mut altair, keys) = altair_with_keyboard();
        for _ in 0..5 {
            altair.step(); // initialize the serial card, EI, HLT
        }
        let was_halted = altair.is_halted();
        keys.borrow_mut().push_back(b'A');

        let cycles = altair.step(); // PINT, open-bus RST 7
        let handler = altair.cpu.registers.pc;
        let awake = !altair.is_halted();
        let in_handler = altair.interrupts_enabled();
        for _ in 0..4 {
            altair.step(); // IN 11H; STA 2000H; EI; RET
        }
        let resumed = altair.cpu.registers.pc;
        for _ in 0..3 {
            altair.step(); // MVI B,42H; DI; HLT
        }

        assert!(was_halted);
        assert_eq!(cycles, 11);
        assert_eq!(handler, 0x0038);
        assert!(awake);
        assert!(!in_handler);
        assert_eq!(altair.backplane.read(0x2000), b'A');
        assert_eq!(resumed, 0x0109);
        assert_eq!(altair.cpu.registers.b, 0x42);
        assert_eq!(altair.cpu.registers.sp, 0xF000);
        assert!(altair.is_halted());
        assert!(!altair.interrupts_enabled());
    }

    #[test]
    fn pending_serial_interrupt_waits_for_ei_and_hlt() {
        let (mut altair, keys) = altair_with_keyboard();
        keys.borrow_mut().push_back(b'A');

        for _ in 0..5 {
            altair.step(); // the pending request must not skip EI or HLT
        }
        let halted = altair.is_halted();
        let before = altair.cpu.registers.pc;
        let cycles = altair.step();

        assert!(halted);
        assert_eq!(before, 0x0109);
        assert_eq!(cycles, 11);
        assert_eq!(altair.cpu.registers.pc, 0x0038);
    }

    #[test]
    fn di_keeps_halted_cpu_asleep_despite_serial_interrupt() {
        let (mut altair, keys) = altair_with_keyboard();
        altair.backplane.write(0x0107, 0xF3); // DI instead of EI
        keys.borrow_mut().push_back(b'A');
        for _ in 0..5 {
            altair.step();
        }
        let before = altair.cpu.registers;

        let cycles = altair.step();
        let pending = altair.backplane.interrupt_pending();

        assert_eq!(cycles, i8080::HALTED_STEP_CYCLES);
        assert!(pending);
        assert!(altair.is_halted());
        assert_eq!(altair.cpu.registers, before);
    }

    #[test]
    fn memory_crosses_from_first_card_to_second() {
        let (mut altair, screen) = altair_with_screen();
        toggle_in(&mut altair, 0x7FFF, b"YZ");
        // 0000H: LDA 7FFFH; OUT 11H; LDA 8000H; OUT 11H; HLT
        toggle_in(
            &mut altair,
            0x0000,
            &[
                0x3A, 0xFF, 0x7F, 0xD3, 0x11, 0x3A, 0x00, 0x80, 0xD3, 0x11, 0x76,
            ],
        );

        run_until_halted(&mut altair);

        assert_eq!(*screen.borrow(), b"YZ");
    }

    #[test]
    fn in_ffh_reads_upper_eight_switches() {
        let (mut altair, screen) = altair_with_screen();
        // 0000H: IN 0FFH; OUT 11H; HLT
        toggle_in(&mut altair, 0x0000, &[0xDB, 0xFF, 0xD3, 0x11, 0x76]);
        altair.front_panel().set_switches(0x4200);

        run_until_halted(&mut altair);

        assert_eq!(*screen.borrow(), b"B"); // 42H
    }

    #[test]
    fn empty_slot_reads_ffh() {
        let mut altair = Altair::builder()
            .plug(Ram::new(0x0000..=0x00FF).unwrap())
            .build();
        // 0000H: LDA 8000H; HLT
        toggle_in(&mut altair, 0x0000, &[0x3A, 0x00, 0x80, 0x76]);

        run_until_halted(&mut altair);

        assert_eq!(altair.cpu.registers.a, 0xFF);
    }

    #[test]
    fn registers_show_cpu_state() {
        let (mut altair, _) = altair_with_screen();
        // 0000H: LXI H,1234H; HLT
        toggle_in(&mut altair, 0x0000, &[0x21, 0x34, 0x12, 0x76]);

        run_until_halted(&mut altair);

        assert_eq!(altair.registers().hl(), 0x1234);
        assert_eq!(*altair.registers(), altair.cpu.registers);
    }

    #[test]
    fn peek_reads_memory_and_keeps_pc() {
        let (mut altair, _) = altair_with_screen();
        // 0000H: MVI A,42H; STA 8000H; HLT
        toggle_in(&mut altair, 0x0000, &[0x3E, 0x42, 0x32, 0x00, 0x80, 0x76]);
        run_until_halted(&mut altair);
        let pc = altair.cpu.registers.pc;

        let stored = altair.peek(0x8000);
        let opcode = altair.peek(pc - 1);

        assert_eq!(stored, 0x42);
        assert_eq!(opcode, 0x76); // HLT
        assert_eq!(altair.cpu.registers.pc, pc);
    }

    #[test]
    fn lights_show_share_of_cycles() {
        let (mut altair, _) = altair_with_screen();
        // 0000H: MVI A,0FH; OUT 20H
        toggle_in(&mut altair, 0x0000, &[0x3E, 0x0F, 0xD3, 0x20]);
        altair.front_panel().run();

        altair.step();
        altair.step();
        let lights = altair.front_panel().lights();

        // fetch 3EH, read 0FH, fetch D3H, read 20H, output 0FH
        assert_eq!(lights.status[4], 0.2); // OUT
        assert_eq!(lights.status[5], 0.4); // M1
        assert_eq!(lights.data[0], 0.6); // D0 of 0FH, D3H, 0FH
        assert_eq!(lights.address[5], 0.2); // A5 of 2020H
        assert_eq!(lights.wait, 0.0);
    }

    #[test]
    fn halted_cpu_lights_hlta_and_wait() {
        let (mut altair, _) = altair_with_screen();
        toggle_in(&mut altair, 0x0000, &[0x76]); // HLT
        altair.front_panel().run();
        altair.step();
        altair.front_panel().lights();

        altair.step(); // the CPU waits
        let lights = altair.front_panel().lights();

        assert_eq!(lights.status, [0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]); // 8AH
        assert_eq!(lights.address[0], 1.0); // 0001H
        assert_eq!(lights.data, [1.0; 8]); // no card drives the bus
        assert_eq!(lights.wait, 1.0);
    }

    #[test]
    fn trace_step_leaves_lights_as_step_does() {
        let program = [0x3E, 0x41, 0x32, 0x00, 0x80]; // MVI A,41H; STA 8000H
        let (mut stepped, _) = altair_with_screen();
        let (mut traced, _) = altair_with_screen();
        for altair in [&mut stepped, &mut traced] {
            toggle_in(altair, 0x0000, &program);
            altair.front_panel().run();
        }

        stepped.step();
        stepped.step();
        traced.trace_step();
        traced.trace_step();

        assert_eq!(
            traced.front_panel().lights(),
            stepped.front_panel().lights()
        );
    }

    #[test]
    fn trace_step_shows_accepted_interrupt_as_rst_7() {
        let (mut altair, keys) = altair_with_keyboard();
        for _ in 0..5 {
            altair.step(); // initialize the serial card, EI, HLT
        }
        let (_, waiting) = altair.trace_step();
        keys.borrow_mut().push_back(b'A');

        let (cycles, line) = altair.trace_step(); // PINT, open-bus RST 7

        assert_eq!(waiting, None);
        assert_eq!(cycles, 11);
        assert!(
            line.unwrap()
                .to_string()
                .starts_with("0109  FF        RST 7")
        );
    }
}
